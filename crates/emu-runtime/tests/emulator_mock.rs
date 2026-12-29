// The mock core only builds on Unix; on Windows most helpers are unused.
#![cfg_attr(not(unix), allow(unused_imports, dead_code))]
//! `Emulator` phase 2 (SRAM, savestates, zip, options) against the mock core (ADR 0009). Unix only: the mock
//! core is built with the system C compiler.
#![cfg(unix)]
// `EnvGuard` calls `std::env::set_var`, which is `unsafe` (edition 2024).
#![allow(unsafe_code)]

#[path = "../../../tests/support/env_guard.rs"]
mod env_guard;
#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use emu_runtime::{
    CollectSink, Emulator, EmulatorOptions, FrameRgba, InputBackend, JoypadButton, MemoryKind,
    NullInput, RuntimeError, STATE_SLOTS, ScriptedInput, StateFileError, StateHeader, StateSlot,
    decode_state, encode_state,
};
use env_guard::EnvGuard;
use mock_core::Variant;
use test_dir::{TestDir, tmp_vars};

/// One libretro core per process (ADR 0008): tests must not overlap.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

const ROM: &[u8] = b"mock content: any bytes seed the image";

struct Env {
    tmp: TestDir,
}

impl Env {
    fn new() -> Self {
        let env = Self {
            tmp: TestDir::new(),
        };
        fs::create_dir_all(env.roms()).unwrap();
        env
    }

    fn root(&self) -> &Path {
        self.tmp.path()
    }

    fn roms(&self) -> PathBuf {
        self.root().join("roms")
    }

    fn options(&self) -> EmulatorOptions {
        let data = self.root().join("data");
        EmulatorOptions {
            system_dir: data.join("system"),
            save_dir: data.join("saves"),
            cache_dir: data.join("cache"),
            provide_vfs: false,
            state_dir: data.join("states"),
            assets_dir: data.join("assets"),
            core_variables: Vec::new(),
            restore_added_disks: false,
            core_save_scope: emu_runtime::SaveScope::Core,
            fastforward_override: false,
            variable_state_size: false,
            port_devices: Vec::new(),
            ..EmulatorOptions::default()
        }
    }

    fn rom(&self) -> PathBuf {
        let path = self.roms().join("Game (World).bin");
        fs::write(&path, ROM).unwrap();
        path
    }

    fn load(&self, variant: Variant, rom: &Path) -> Result<Emulator, RuntimeError> {
        Emulator::load(&mock_core::build(variant), rom, self.options())
    }
}

/// Runs `n` frames; returns the fingerprint after each one and all audio samples.
fn run(emu: &mut Emulator, input: &mut dyn InputBackend, n: usize) -> (Vec<u64>, Vec<i16>) {
    let mut audio = CollectSink::default();
    let prints = (0..n)
        .map(|_| {
            emu.run_frame(input, &mut audio).unwrap();
            emu.frame().fingerprint()
        })
        .collect();
    (prints, audio.samples)
}

fn dir_names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .map(|rd| {
            rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// A temporary directory private to one test, installed as `TMPDIR` while it lives: the `emu-rust-content-*`
/// folders are then counted here only, never in the shared system temp dir where other test processes write.
/// Declare it after the lock and the `Env`: it is dropped before both, which restores the previous `TMPDIR`
/// (or removes it if there was none). Anything that may start a thread and read the environment (the `Emulator`)
/// must be dropped before this guard.
struct PrivateTmp {
    dir: PathBuf,
    _guard: EnvGuard,
}

impl PrivateTmp {
    fn new(env: &Env) -> Self {
        let dir = env.tmp.private_tmp();
        let guard = EnvGuard::set(&tmp_vars(&dir));
        Self { dir, _guard: guard }
    }

    /// Temporary content directories created by `Emulator::load` for `need_fullpath` cores.
    fn content_dirs(&self) -> BTreeSet<PathBuf> {
        content_dirs_in(&self.dir)
    }
}

fn content_dirs_in(dir: &Path) -> BTreeSet<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let e = e.ok()?;
            e.file_name()
                .to_string_lossy()
                .starts_with("emu-rust-content-")
                .then(|| e.path())
        })
        .collect()
}

#[test]
fn identity_and_paths() {
    let _guard = lock();
    let env = Env::new();
    let emu = env.load(Variant::Default, &env.rom()).unwrap();
    assert_eq!(emu.core_id(), "mock_core_default");
    assert_eq!(emu.game_name(), "Game (World)");
    let opts = env.options();
    assert_eq!(
        emu.sram_path(),
        opts.save_dir.join("mock_core_default/Game (World).srm")
    );
    assert_eq!(
        emu.state_path(9).unwrap(),
        opts.state_dir.join("mock_core_default/Game (World).state9")
    );
    assert!(matches!(
        emu.state_path(STATE_SLOTS),
        Err(RuntimeError::InvalidSlot(10))
    ));
    // The core got `<saves>/<core_id>/` as its save directory; the state folder exists too.
    assert!(
        opts.save_dir
            .join("mock_core_default/mock-was-here.txt")
            .is_file()
    );
    assert!(opts.state_dir.join("mock_core_default").is_dir());
    assert!(
        emu.memory(MemoryKind::SaveRam)
            .is_some_and(|m| m.len() == 2048)
    );
    assert!(emu.memory(MemoryKind::VideoRam).is_none());
}

#[test]
fn serialize_round_trip_is_exact() {
    let _guard = lock();
    let env = Env::new();
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 20);
    let state = emu.serialize_state().unwrap();
    assert_eq!(state.len(), 64);
    let (prints, audio) = run(&mut emu, &mut NullInput, 30);
    emu.unserialize_state(&state).unwrap();
    assert_eq!(emu.serialize_state().unwrap(), state);
    let (again, audio_again) = run(&mut emu, &mut NullInput, 30);
    assert_eq!(prints, again);
    assert_eq!(audio, audio_again);
    assert!(!audio.is_empty());

    assert!(emu.unserialize_state(b"garbage").is_err());
}

#[test]
fn state_slots_survive_sessions() {
    let _guard = lock();
    let env = Env::new();
    let rom = env.rom();
    let (prints, audio) = {
        let mut emu = env.load(Variant::Default, &rom).unwrap();
        assert!(emu.state_info(3).is_none());
        run(&mut emu, &mut NullInput, 15);
        let path = emu.save_state(3).unwrap();
        assert_eq!(path, emu.state_path(3).unwrap());
        let (header, _) = emu.state_info(3).unwrap();
        assert_eq!(header.core_id, "mock_core_default");
        assert_eq!(header.core_version, "1.0");
        assert_eq!(header.game, "Game (World)");
        assert!(header.created_unix > 1_700_000_000);

        let (prints, audio) = run(&mut emu, &mut NullInput, 25);
        emu.load_state(3).unwrap();
        assert_eq!(
            run(&mut emu, &mut NullInput, 25),
            (prints.clone(), audio.clone())
        );
        assert!(matches!(
            emu.save_state(10),
            Err(RuntimeError::InvalidSlot(10))
        ));
        assert!(matches!(emu.load_state(4), Err(RuntimeError::Io { .. })));
        let dir = emu.state_path(3).unwrap().parent().unwrap().to_path_buf();
        assert_eq!(
            dir_names(&dir),
            BTreeSet::from(["Game (World).state3".into()])
        );
        (prints, audio)
    };

    // Second session: the file alone restores the exact state.
    let mut emu = env.load(Variant::Default, &rom).unwrap();
    run(&mut emu, &mut NullInput, 3);
    emu.load_state(3).unwrap();
    assert_eq!(run(&mut emu, &mut NullInput, 25), (prints, audio));
}

#[test]
fn a_slot_is_empty_until_a_state_is_saved_in_it() {
    let _guard = lock();
    let env = Env::new();
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 3);
    assert_eq!(emu.state_slot(2), StateSlot::Empty);
    assert_eq!(emu.state_slot(STATE_SLOTS), StateSlot::Empty);

    let start = unix_now();
    emu.save_state(2).unwrap();
    let end = unix_now();
    let StateSlot::Saved { created_unix } = emu.state_slot(2) else {
        panic!("{:?}", emu.state_slot(2));
    };
    assert!((start..=end).contains(&created_unix), "{created_unix}");
    assert_eq!(emu.state_slot(3), StateSlot::Empty);
}

#[test]
fn a_slot_that_holds_anything_else_is_unreadable() {
    let _guard = lock();
    let env = Env::new();
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 3);
    let good = fs::read(emu.save_state(0).unwrap()).unwrap();

    let slot_path = |slot| emu.state_path(slot).unwrap();
    fs::write(slot_path(0), &good[..20]).unwrap();
    fs::write(slot_path(1), b"").unwrap();
    fs::write(slot_path(2), b"not a state").unwrap();
    fs::create_dir(slot_path(3)).unwrap();
    std::os::unix::fs::symlink(env.root().join("missing"), slot_path(4)).unwrap();
    for (slot, what) in ["cut", "no byte", "other file", "folder", "broken link"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(emu.state_slot(slot as u8), StateSlot::Unreadable, "{what}");
    }
    assert_eq!(emu.state_slot(5), StateSlot::Empty);
}

/// What is kept of a channel: 5 bits.
fn kept(v: u32) -> u8 {
    let v = (v & 0xff) >> 3;
    (v * 8 + v / 4) as u8
}

fn rgb(picture: &FrameRgba, x: u32, y: u32) -> [u8; 3] {
    let at = (y * picture.width() + x) as usize * 4;
    picture.pixels()[at..at + 3].try_into().unwrap()
}

#[test]
fn a_state_shows_its_picture_in_another_session() {
    let _guard = lock();
    let env = Env::new();
    // The picture has the size of the image: pixels are compared one by one.
    let _vars = EnvGuard::set(&[("MOCK_GEOMETRY", "320x160,2")]);
    let rom = env.rom();
    let saved = {
        let mut emu = env.load(Variant::Default, &rom).unwrap();
        run(&mut emu, &mut NullInput, 2);
        emu.save_state(1).unwrap();
        emu.state_slot(1)
    };

    let emu = env.load(Variant::Default, &rom).unwrap();
    let (slot, picture) = emu.state_preview(1);
    assert!(matches!(slot, StateSlot::Saved { .. }), "{slot:?}");
    assert_eq!(slot, saved);
    let picture = picture.expect("a picture");
    assert_eq!((picture.width(), picture.height()), (320, 160));
    for y in 0..160 {
        for x in 0..320 {
            assert_eq!(
                rgb(&picture, x, y),
                [kept(x), kept(y), kept(x >> 8)],
                "{x},{y}"
            );
        }
    }
    assert_eq!(emu.state_preview(2), (StateSlot::Empty, None));
    assert_eq!(emu.state_preview(STATE_SLOTS), (StateSlot::Empty, None));
}

/// Plays 2 frames with `vars`, saves in slot 0 and reads the picture back.
fn picture_with(vars: &[(&str, &str)]) -> Option<FrameRgba> {
    let env = Env::new();
    let _vars = EnvGuard::set(vars);
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 2);
    emu.save_state(0).unwrap();
    let (slot, picture) = emu.state_preview(0);
    assert!(matches!(slot, StateSlot::Saved { .. }), "{slot:?}");
    emu.load_state(0).unwrap();
    picture
}

#[test]
fn a_picture_has_the_shape_of_the_screen() {
    let _guard = lock();
    for (geometry, size) in [
        ("320x240,1.3333334", (213, 160)),
        ("160x144,1.1111112", (178, 160)),
        ("256x224,2", (320, 160)),
        // Too wide for the height.
        ("320x16,20", (320, 16)),
        ("320x200,2.5", (320, 128)),
        // No usable ratio: that of the pixels.
        ("256x240,0", (171, 160)),
        ("256x240,-1", (171, 160)),
        ("256x240,nan", (171, 160)),
        ("256x240,inf", (171, 160)),
        ("256x240,-inf", (171, 160)),
        ("1x1,1", (160, 160)),
        ("64x48,1e30", (320, 1)),
        ("64x48,1e-30", (1, 160)),
    ] {
        let picture = picture_with(&[("MOCK_GEOMETRY", geometry)]).expect(geometry);
        assert_eq!((picture.width(), picture.height()), size, "{geometry}");
    }

    // Enlarged: each pixel is a square.
    let picture = picture_with(&[("MOCK_GEOMETRY", "4x2,2")]).unwrap();
    for (x, y) in [(0, 0), (79, 79), (80, 79), (159, 80), (240, 0), (319, 159)] {
        assert_eq!(rgb(&picture, x, y), [kept(x / 80), kept(y / 80), 0]);
    }
    // Shrunk: a column is the average of the row, (0 + ... + 255 + 0 + ... + 63) / 320 = 108.3 in red.
    let picture = picture_with(&[("MOCK_GEOMETRY", "320x160,1e-30")]).unwrap();
    for y in 0..160 {
        assert_eq!(rgb(&picture, 0, y), [kept(108), kept(y), 0], "{y}");
    }
}

#[test]
fn a_state_without_any_image_is_saved_without_a_picture() {
    let _guard = lock();
    assert_eq!(picture_with(&[("MOCK_NO_FRAME", "1")]), None);
}

#[test]
fn an_image_repeated_by_the_core_is_the_picture() {
    let _guard = lock();
    let vars = [("MOCK_GEOMETRY", "320x160,2"), ("MOCK_DUPE_AT_FRAME", "1")];
    let picture = picture_with(&vars).expect("a picture");
    assert_eq!(rgb(&picture, 100, 50), [kept(100), kept(50), 0]);
}

/// The image on screen is the one of before until the core sends another.
#[test]
fn a_picture_is_never_that_of_another_moment() {
    let _guard = lock();
    let env = Env::new();
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 5);
    emu.save_state(0).unwrap();
    let has_picture = |emu: &mut Emulator| {
        emu.save_state(1).unwrap();
        emu.state_preview(1).1.is_some()
    };
    assert!(has_picture(&mut emu));

    type Jump = fn(&mut Emulator);
    let jumps: [(&str, Jump); 4] = [
        ("state", |emu| emu.load_state(0).unwrap()),
        ("raw state", |emu| {
            let now = emu.serialize_state().unwrap();
            emu.unserialize_state(&now).unwrap();
        }),
        ("reset", |emu| emu.reset()),
        ("reset with keys", |emu| emu.reset_with_keys(&[])),
    ];
    for (what, jump) in jumps {
        jump(&mut emu);
        assert!(!has_picture(&mut emu), "{what}");
        run(&mut emu, &mut NullInput, 1);
        assert!(has_picture(&mut emu), "{what}, then an image");
    }
    // Nothing was loaded: the game and its image are the same.
    emu.load_state(7).unwrap_err();
    assert!(has_picture(&mut emu));
    drop(emu);

    // A repeated image is still the one of before.
    let _vars = EnvGuard::set(&[("MOCK_DUPE_AT_FRAME", "3")]);
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 5);
    emu.load_state(0).unwrap();
    run(&mut emu, &mut NullInput, 1);
    assert!(!has_picture(&mut emu));
}

fn le_u32(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize
}

/// The limits of 8.6.0, which has to load the states of today.
#[test]
fn a_picture_hard_to_compress_stays_within_the_limits_of_8_6_0() {
    let _guard = lock();
    let env = Env::new();
    let _vars = EnvGuard::set(&[("MOCK_GEOMETRY", "320x240,2"), ("MOCK_NOISE", "1")]);
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 2);
    let state = fs::read(emu.save_state(0).unwrap()).unwrap();
    let picture = emu.state_preview(0).1.expect("a picture");
    assert_eq!(picture.width(), 2 * picture.height());
    assert!(picture.width() < 320, "{}", picture.width());

    let header_len = le_u32(&state[12..]);
    assert!(header_len <= 40_960, "{header_len}");
    let header = std::str::from_utf8(&state[16..16 + header_len]).unwrap();
    let lines: Vec<&str> = header.strip_suffix('\n').unwrap().split('\n').collect();
    assert!(lines.iter().all(|l| l.contains('=')));
    let pictures = lines.iter().filter(|l| l.starts_with("picture=")).count();
    assert_eq!(pictures, 1);
    assert!(lines.last().unwrap().starts_with("picture="));
    // The payload of the mock core has 64 bytes; its length and its checksum have 8 each.
    assert_eq!(le_u32(&state[16 + header_len..]), 64);
    assert_eq!(state.len(), 16 + header_len + 8 + 64 + 8);
    assert!(state.len() <= 64 + 65_536);
}

/// The size of the states of some cores changes: a picture must not use up the slack left for it.
#[test]
fn a_picture_does_not_count_in_the_size_of_a_state() {
    let _guard = lock();
    let env = Env::new();
    // States of 60000 bytes, then of 64 from the 20th frame.
    let _vars = EnvGuard::set(&[
        ("MOCK_GEOMETRY", "320x240,2"),
        ("MOCK_NOISE", "1"),
        ("MOCK_STATE_SIZE", "60000,64"),
    ]);
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 2);
    let path = emu.save_state(0).unwrap();
    assert!(fs::metadata(path).unwrap().len() > 64 + 65_536);
    run(&mut emu, &mut NullInput, 30);
    emu.load_state(0).unwrap();
}

/// `state` with another text of picture.
fn with_picture(state: &[u8], picture: &[u8]) -> Vec<u8> {
    let end = 16 + le_u32(&state[12..]);
    let key = b"\npicture=";
    let at = state.windows(key.len()).position(|w| w == key).unwrap();
    let mut header = state[16..at].to_vec();
    header.extend_from_slice(key);
    header.extend_from_slice(picture);
    header.push(b'\n');
    let mut out = state[..12].to_vec();
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(&state[end..]);
    out
}

/// A grey PNG image, with a comment.
fn png(width: u32, height: u32, color: png::ColorType, comment: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .add_text_chunk("Comment".into(), comment.into())
        .unwrap();
    let mut writer = encoder.write_header().unwrap();
    let len = width as usize * height as usize * color.samples();
    writer.write_image_data(&vec![128; len]).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn a_damaged_picture_only_costs_the_picture() {
    let _guard = lock();
    let env = Env::new();
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 3);
    let path = emu.save_state(0).unwrap();
    let state = fs::read(&path).unwrap();
    let saved = emu.state_slot(0);
    let expected = emu.serialize_state().unwrap();

    let base64 = |bytes: &[u8]| STANDARD_NO_PAD.encode(bytes).into_bytes();
    let good = png(320, 160, png::ColorType::Rgb, "");
    fs::write(&path, with_picture(&state, &base64(&good))).unwrap();
    assert!(emu.state_preview(0).1.is_some(), "the picture of the test");

    let changed = |at: usize, byte: u8| {
        let mut text = base64(&good);
        text[at] = byte;
        text
    };
    let middle = good.windows(4).position(|w| w == b"IDAT").unwrap() + 10;
    let mut flipped = good.clone();
    flipped[middle] ^= 1;
    let cases = [
        ("not UTF-8", changed(40, 0xff)),
        ("line break", changed(40, b'\n')),
        ("not base64", changed(40, b'!')),
        ("bad checksum", base64(&flipped)),
        ("cut", base64(&good[..middle])),
        ("end missing", base64(&good[..good.len() - 12])),
        ("not a PNG", base64(b"GIF89a")),
        ("too wide", base64(&png(321, 160, png::ColorType::Rgb, ""))),
        ("too high", base64(&png(320, 161, png::ColorType::Rgb, ""))),
        ("huge", base64(&png(60_000, 100, png::ColorType::Rgb, ""))),
        ("grey", base64(&png(32, 16, png::ColorType::Grayscale, ""))),
        (
            "text too long",
            base64(&png(32, 16, png::ColorType::Rgb, &"x".repeat(31_000))),
        ),
        ("empty", Vec::new()),
    ];
    for (what, picture) in cases {
        fs::write(&path, with_picture(&state, &picture)).unwrap();
        let (slot, picture) = emu.state_preview(0);
        assert_eq!((slot, picture.is_some()), (saved, false), "{what}");
        assert_eq!(emu.state_slot(0), saved, "{what}");
        run(&mut emu, &mut NullInput, 2);
        emu.load_state(0).expect(what);
        assert_eq!(emu.serialize_state().unwrap(), expected, "{what}");
    }
}

#[test]
fn a_state_of_8_6_0_has_no_picture_and_loads() {
    let _guard = lock();
    let env = Env::new();
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 3);
    let path = emu.save_state(0).unwrap();
    let state = fs::read(&path).unwrap();
    let (header, payload) = decode_state(&state).unwrap();
    let old = encode_state(&header, payload);
    assert!(!old.windows(8).any(|w| w == b"picture="));
    fs::write(&path, old).unwrap();
    let created_unix = header.created_unix;
    assert_eq!(
        emu.state_preview(0),
        (StateSlot::Saved { created_unix }, None)
    );
    emu.load_state(0).unwrap();
}

#[test]
fn bad_state_files_leave_the_game_intact() {
    let _guard = lock();
    let env = Env::new();
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    run(&mut emu, &mut NullInput, 10);
    let path = emu.save_state(0).unwrap();
    let good = fs::read(&path).unwrap();
    run(&mut emu, &mut NullInput, 7);
    let before = emu.serialize_state().unwrap();

    let (header, payload) = decode_state(&good).unwrap();
    let foreign = encode_state(
        &StateHeader {
            core_id: "snes9x".into(),
            ..header.clone()
        },
        payload,
    );
    let mut flipped = good.clone();
    let last_payload_byte = flipped.len() - 9;
    flipped[last_payload_byte] ^= 1;
    // Valid container, payload the core rejects.
    let rejected = encode_state(&header, &[0u8; 64]);

    let cases: [(&str, &[u8]); 4] = [
        ("truncated", &good[..good.len() - 1]),
        ("flipped", &flipped),
        ("foreign", &foreign),
        ("rejected", &rejected),
    ];
    for (what, bytes) in cases {
        fs::write(&path, bytes).unwrap();
        let err = emu.load_state(0).unwrap_err();
        match what {
            "truncated" => assert!(matches!(
                err,
                RuntimeError::StateFile(StateFileError::Truncated)
            )),
            "flipped" => assert!(matches!(
                err,
                RuntimeError::StateFile(StateFileError::Checksum)
            )),
            "foreign" => assert!(
                matches!(&err, RuntimeError::StateFile(StateFileError::WrongCore { expected, found })
                    if expected == "mock_core_default" && found == "snes9x"),
                "{err}"
            ),
            _ => assert!(matches!(err, RuntimeError::Libretro(_)), "{err}"),
        }
        assert_eq!(emu.serialize_state().unwrap(), before, "{what}");
    }
    // Unreadable header: not listed in the menu.
    fs::write(&path, &good[..20]).unwrap();
    assert!(emu.state_info(0).is_none());
}

#[test]
fn sram_persists_between_sessions() {
    let _guard = lock();
    let env = Env::new();
    let rom = env.rom();
    let sram_path;
    let expected: Vec<u8>;
    {
        let mut emu = env.load(Variant::Default, &rom).unwrap();
        sram_path = emu.sram_path();
        run(&mut emu, &mut NullInput, 5);
        assert!(
            !emu.flush_sram().unwrap(),
            "unchanged SRAM must not be written"
        );
        assert!(!sram_path.exists());

        let mut start = ScriptedInput::new().press(0, JoypadButton::Start, 7..8);
        run(&mut emu, &mut start, 10);
        let sram = emu.memory(MemoryKind::SaveRam).unwrap();
        assert_eq!(&sram[..5], &[7, 0, 0, 0, 0xA5]);
        assert!(emu.flush_sram().unwrap());
        assert!(!emu.flush_sram().unwrap());
        assert_eq!(
            fs::read(&sram_path).unwrap(),
            emu.memory(MemoryKind::SaveRam).unwrap()
        );

        // Changed again but not flushed: `Drop` writes it.
        let mut start = ScriptedInput::new().press(0, JoypadButton::Start, 20..21);
        run(&mut emu, &mut start, 10);
        expected = emu.memory(MemoryKind::SaveRam).unwrap().to_vec();
        assert_eq!(&expected[..5], &[20, 0, 0, 0, 0xA5]);
    }
    assert_eq!(fs::read(&sram_path).unwrap(), expected);
    // The game-identity registry (2.1) and its lock live there too.
    let names: BTreeSet<String> = dir_names(sram_path.parent().unwrap())
        .into_iter()
        .filter(|n| !n.starts_with(".emu-rust-games"))
        .collect();
    assert_eq!(
        names,
        BTreeSet::from(["Game (World).srm".into(), "mock-was-here.txt".into()]),
        "no temporary file left"
    );

    let mut emu = env.load(Variant::Default, &rom).unwrap();
    assert_eq!(
        emu.memory(MemoryKind::SaveRam).unwrap(),
        expected.as_slice()
    );
    run(&mut emu, &mut NullInput, 3);
    assert!(!emu.flush_sram().unwrap());
    drop(emu);

    // Shorter file: prefix restored, the rest is the core's own initial content.
    fs::write(&sram_path, [1, 2, 3]).unwrap();
    let emu = env.load(Variant::Default, &rom).unwrap();
    let sram = emu.memory(MemoryKind::SaveRam).unwrap();
    assert_eq!(&sram[..4], &[1, 2, 3, 0]);
    drop(emu);
    assert_eq!(
        fs::read(&sram_path).unwrap(),
        [1, 2, 3],
        "nothing changed: not rewritten"
    );
}

#[test]
fn unreadable_sram_fails_the_load_without_overwriting() {
    let _guard = lock();
    let env = Env::new();
    let rom = env.rom();
    let sram_path = {
        let emu = env.load(Variant::Default, &rom).unwrap();
        emu.sram_path()
    };
    // A directory where the file should be: reading fails with something other than NotFound.
    fs::create_dir_all(&sram_path).unwrap();
    assert!(matches!(
        env.load(Variant::Default, &rom),
        Err(RuntimeError::Io { path, .. }) if path == sram_path
    ));
    assert!(sram_path.is_dir());
}

#[test]
fn options_and_messages() {
    let _guard = lock();
    let env = Env::new();
    let mut emu = env.load(Variant::Default, &env.rom()).unwrap();
    let options = emu.options();
    let keys: Vec<_> = options.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["mock_color", "mock_speed"]);
    assert!(
        options
            .iter()
            .all(|o| o.category.as_deref() == Some("video"))
    );
    let categories = emu.option_categories();
    assert_eq!(categories.len(), 1);
    assert_eq!(categories[0].key, "video");

    run(&mut emu, &mut NullInput, 12);
    let messages = emu.take_messages();
    assert!(
        messages.iter().any(|m| m.text.contains("frame 10")),
        "{messages:?}"
    );
    assert!(emu.take_messages().is_empty());

    let state = emu.serialize_state().unwrap();
    let (red, _) = run(&mut emu, &mut NullInput, 1);
    emu.unserialize_state(&state).unwrap();
    emu.set_option("mock_color", "green").unwrap();
    let (green, _) = run(&mut emu, &mut NullInput, 1);
    assert_ne!(red, green);
    assert_eq!(
        emu.options()
            .iter()
            .find(|o| o.key == "mock_color")
            .map(|o| o.current.as_str()),
        Some("green")
    );
    assert!(emu.set_option("mock_color", "purple").is_err());
    assert!(emu.set_option("no_such_key", "1").is_err());
    emu.set_fast_forwarding(true);
    emu.set_fast_forwarding(false);
}

#[test]
fn core_variables_are_applied() {
    let _guard = lock();
    let env = Env::new();
    let rom = env.rom();
    let mut emu = env.load(Variant::Default, &rom).unwrap();
    let (red, _) = run(&mut emu, &mut NullInput, 2);
    drop(emu);
    let mut options = env.options();
    options.core_variables = vec![("mock_color".into(), "blue".into())];
    let mut emu = Emulator::load(&mock_core::build(Variant::Default), &rom, options).unwrap();
    let (blue, _) = run(&mut emu, &mut NullInput, 2);
    assert_ne!(red, blue);
}

// ---- zip ----

/// Stored-only zip with full control over names and declared sizes (malicious archives).
fn build_zip(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data, declared) in entries {
        let offset = out.len() as u32;
        let size = declared.unwrap_or(data.len() as u32);
        let mut common = Vec::new();
        for v in [20u16, 0, 0, 0, 0] {
            common.extend_from_slice(&v.to_le_bytes()); // version, flags, stored, time, date
        }
        common.extend_from_slice(&crc32(data).to_le_bytes());
        common.extend_from_slice(&size.to_le_bytes());
        common.extend_from_slice(&size.to_le_bytes());
        common.extend_from_slice(&(name.len() as u16).to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&common);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&common);
        central.extend_from_slice(&[0; 8]); // comment len, disk, internal attrs, external attrs (part)
        central.extend_from_slice(&[0; 2]);
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    out
}

fn write_zip(env: &Env, name: &str, entries: &[(&str, &[u8], Option<u32>)]) -> PathBuf {
    let path = env.roms().join(name);
    fs::write(&path, build_zip(entries)).unwrap();
    path
}

/// The zip's entry must give exactly the image and sound of the plain file, in both content modes.
#[test]
fn zip_matches_plain_file() {
    let _guard = lock();
    for variant in [Variant::Default, Variant::NeedFullpath] {
        let env = Env::new();
        let reference = {
            let mut emu = env.load(variant, &env.rom()).unwrap();
            run(&mut emu, &mut NullInput, 20)
        };
        let zip = write_zip(
            &env,
            "Zipped (Europe).zip",
            &[
                ("readme.txt", b"not a rom", None),
                ("sub/dir/game.bin", ROM, None),
                ("second.bin", b"other content", None),
            ],
        );
        let tmp = PrivateTmp::new(&env);
        let temp_before = tmp.content_dirs();
        let mut emu = env.load(variant, &zip).unwrap();
        assert_eq!(emu.game_name(), "Zipped (Europe)");
        let created: Vec<_> = tmp
            .content_dirs()
            .difference(&temp_before)
            .cloned()
            .collect();
        // In memory too: `info->path` must name a real file (path-only cores such as handy).
        assert_eq!(created.len(), 1, "{variant:?} {created:?}");
        // `.in-use` is locked while the game is played.
        assert_eq!(
            dir_names(&created[0]),
            BTreeSet::from([".in-use".into(), "game.bin".into()])
        );
        assert_eq!(run(&mut emu, &mut NullInput, 20), reference, "{variant:?}");
        drop(emu);
        assert!(
            created.iter().all(|d| !d.exists()),
            "temporary content left after drop: {created:?}"
        );
    }
}

#[test]
fn malicious_zips_are_contained() {
    let _guard = lock();
    for variant in [Variant::Default, Variant::NeedFullpath] {
        let env = Env::new();
        let roms = env.roms();
        let tmp = PrivateTmp::new(&env);
        let temp_before = tmp.content_dirs();

        // Zip-slip: the entry's directories are ignored, only its base name is used.
        let zip = write_zip(
            &env,
            "slip.zip",
            &[("../../evil.bin", ROM, None), ("/abs/evil2.bin", ROM, None)],
        );
        let mut emu = env.load(variant, &zip).unwrap();
        run(&mut emu, &mut NullInput, 2);
        drop(emu);
        assert!(!roms.join("../evil.bin").exists());
        assert!(!roms.join("../../evil.bin").exists());
        assert!(!env.root().join("evil.bin").exists());
        assert_eq!(tmp.content_dirs(), temp_before, "{variant:?}");

        let zip = write_zip(&env, "huge.zip", &[("big.bin", b"tiny", Some(u32::MAX))]);
        assert!(matches!(
            env.load(variant, &zip),
            Err(RuntimeError::ContentTooLarge { size, .. }) if size == u64::from(u32::MAX)
        ));

        let zip = write_zip(&env, "empty.zip", &[]);
        assert!(matches!(
            env.load(variant, &zip),
            Err(RuntimeError::NoContentInArchive(p)) if p == zip
        ));
        let zip = write_zip(
            &env,
            "docs.zip",
            &[("dir/", b"", None), ("a.txt", b"x", None)],
        );
        assert!(matches!(
            env.load(variant, &zip),
            Err(RuntimeError::NoContentInArchive(_))
        ));

        let zip = roms.join("broken.zip");
        fs::write(&zip, b"PK\x03\x04 definitely not an archive").unwrap();
        assert!(matches!(
            env.load(variant, &zip),
            Err(RuntimeError::Archive { .. })
        ));

        // Nothing written next to the archives, and every temporary directory cleaned up after failures.
        assert_eq!(
            dir_names(&roms),
            BTreeSet::from([
                "broken.zip".into(),
                "docs.zip".into(),
                "empty.zip".into(),
                "huge.zip".into(),
                "slip.zip".into(),
            ])
        );
        assert_eq!(tmp.content_dirs(), temp_before, "{variant:?}");
    }
}
