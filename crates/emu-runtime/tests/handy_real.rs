//! 8.0.2, proof with the real handy core (Atari Lynx): the button names it announces reach the emulator, as the
//! mock core in its "handy shape" (`handy_shape_mock.rs`) claims.
//!
//! Content: TreeJumper (OldAtAtari, GPL-3.0, Atari Lynx homebrew, 27590 bytes), pinned by commit and SHA-256 in
//! `scripts/fetch-test-assets.sh`. Never a commercial ROM.
//!
//! Ignored (it downloads a core): run `scripts/fetch-test-assets.sh --with-8.0` then
//! `cargo test -p emu-runtime --test handy_real -- --ignored --test-threads=1 --nocapture`.
#![cfg(unix)]

#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use emu_runtime::{
    CollectSink, ContentSpec, DryRunOutcome, DryRunRequest, Emulator, EmulatorOptions, NullInput,
    dry_run, identity_request_for, resolve_game_identity,
};
use test_dir::TestDir;

/// One libretro core per process at a time (ADR 0008).
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn require(path: PathBuf) -> PathBuf {
    assert!(
        path.is_file(),
        "missing test asset {}: run scripts/fetch-test-assets.sh --with-8.0",
        path.display()
    );
    path
}

fn core() -> PathBuf {
    require(root().join("tests").join("cores").join("handy_libretro.so"))
}

fn rom() -> PathBuf {
    require(
        root()
            .join("tests")
            .join("roms")
            .join("lynx")
            .join("treeJumper.lnx"),
    )
}

fn options(data: &Path) -> EmulatorOptions {
    for sub in ["system", "saves", "states", "assets"] {
        fs::create_dir_all(data.join(sub)).unwrap();
    }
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

/// Like the app: identity resolved first, then `Emulator::load_content_as`.
fn launch(data: &Path) -> Emulator {
    let opts = options(data);
    let spec = ContentSpec::File(rom());
    let (saves, states) = (opts.save_dir.join("handy"), opts.state_dir.join("handy"));
    let mut request = identity_request_for(&spec, &saves, &states);
    request.scope = opts.core_save_scope;
    let identity = resolve_game_identity(&request).unwrap();
    Emulator::load_content_as(&core(), spec, identity, opts).expect("handy loads the homebrew")
}

/// Joypad descriptors of port 0 as `(id, description)`, sorted by id.
fn announced(emu: &Emulator) -> Vec<(u32, String)> {
    let mut names: Vec<(u32, String)> = emu
        .input_descriptors()
        .iter()
        .filter(|d| d.port == 0 && d.device == 1)
        .map(|d| (d.id, d.description.clone()))
        .collect();
    names.sort();
    names
}

/// The six names handy gives to the buttons it uses (RETRO_DEVICE_ID_JOYPAD_*: B 0, Select 2, Start 3, A 8, L 10, R 11).
/// The raw names carry no "(L)": the UI adds the button to the display ("L — Option 1").
fn assert_handy_names(names: &[(u32, String)]) {
    let name = |id: u32| {
        names
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, n)| n.as_str())
    };
    assert_eq!(name(0), Some("B"), "B: {names:?}");
    assert_eq!(name(8), Some("A"), "A: {names:?}");
    assert_eq!(name(10), Some("Option 1"), "L: {names:?}");
    assert_eq!(name(11), Some("Option 2"), "R: {names:?}");
    assert_eq!(name(3), Some("Pause"), "Start: {names:?}");
    assert_eq!(name(2), Some("Rotate screen"), "Select: {names:?}");
}

#[test]
#[ignore = "needs scripts/fetch-test-assets.sh --with-8.0 (downloads the handy core)"]
fn real_handy_announces_its_button_names_after_a_launch_like_the_app() {
    let _guard = lock();
    let tmp = TestDir::new();
    let data = tmp.path();
    let mut emu = launch(data);
    let before = announced(&emu);
    println!("handy descriptors at load: {before:?}");
    // Some cores declare them in `retro_run` instead: look again after a few frames.
    let mut audio = CollectSink::default();
    for _ in 0..10 {
        emu.run_frame(&mut NullInput, &mut audio).unwrap();
    }
    let after = announced(&emu);
    println!("handy descriptors after 10 frames: {after:?}");
    assert_handy_names(&after);
}

/// The first launch of a system runs a dry run (probe) before the game: its core must not erase what the launch
/// receives afterwards.
#[test]
#[ignore = "needs scripts/fetch-test-assets.sh --with-8.0 (downloads the handy core)"]
fn real_handy_names_survive_a_dry_run_before_the_launch() {
    let _guard = lock();
    let tmp = TestDir::new();
    let data = tmp.path();
    let system = data.join("system");
    fs::create_dir_all(&system).unwrap();
    let report = dry_run(&DryRunRequest {
        core: core(),
        content: Some(rom()),
        system_dir: system,
        scratch_dir: data.join("scratch"),
        copy_dir: Some(data.join("scratch").join("core-copies")),
        options: Vec::new(),
        provide_vfs: false,
        frames: 30,
    });
    assert_eq!(report.outcome, DryRunOutcome::Ran, "{report:?}");
    println!("dry run descriptors: {:?}", report.descriptors);
    let emu = launch(data);
    let names = announced(&emu);
    println!("handy descriptors after the dry run: {names:?}");
    assert_handy_names(&names);
}
