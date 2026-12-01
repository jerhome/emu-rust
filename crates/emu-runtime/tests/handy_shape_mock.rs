// The mock core only builds on Unix.
#![cfg(unix)]
// `std::env::set_var` is `unsafe` (edition 2024).
#![allow(unsafe_code)]
//! Defects of the 8.0.1 triage, reproduced with the mock core in its "handy shape":
//! - `MOCK_PATH_ONLY`: a core that only reads `game->path` (a virtual path of a zip entry aborts the process);
//! - `MOCK_HANDY_DESCRIPTORS`: the ten static input descriptors handy declares in `retro_load_game`.
//!
//! The first group runs the load in a child process (the re-executed test binary) because the failure is an
//! `abort()` that no Rust code can survive. `MOCK_*` variables are process-global: tests are serialised.

#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

use emu_runtime::{
    CollectSink, ContentSpec, Emulator, EmulatorOptions, NullInput, identity_request_for,
    resolve_game_identity,
};
use mock_core::Variant;

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const ROM: &[u8] = b"mock content: any bytes seed the image";
const CHILD_ENV: &str = "EMU_HANDY_SHAPE_CHILD";

fn options(root: &Path) -> EmulatorOptions {
    let data = root.join("data");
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
    }
}

/// One stored zip entry (no compression); same layout as `emulator_mock.rs`.
fn build_zip(name: &str, data: &[u8]) -> Vec<u8> {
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
    let crc = !crc;
    let size = data.len() as u32;
    let mut common = Vec::new();
    for v in [20u16, 0, 0, 0, 0] {
        common.extend_from_slice(&v.to_le_bytes());
    }
    common.extend_from_slice(&crc.to_le_bytes());
    common.extend_from_slice(&size.to_le_bytes());
    common.extend_from_slice(&size.to_le_bytes());
    common.extend_from_slice(&(name.len() as u16).to_le_bytes());
    common.extend_from_slice(&0u16.to_le_bytes());
    let mut out = Vec::new();
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    out.extend_from_slice(&common);
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(data);
    let mut central = Vec::new();
    central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    central.extend_from_slice(&20u16.to_le_bytes());
    central.extend_from_slice(&common);
    central.extend_from_slice(&[0; 10]);
    central.extend_from_slice(&0u32.to_le_bytes());
    central.extend_from_slice(name.as_bytes());
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    out
}

fn content_temp_dirs() -> BTreeSet<PathBuf> {
    fs::read_dir(std::env::temp_dir())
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

/// Like `app.rs`: identity resolved first, then `Emulator::load_content_as`.
fn launch(core: &Path, rom: &Path, root: &Path) -> Result<Emulator, emu_runtime::RuntimeError> {
    let opts = options(root);
    let spec = ContentSpec::File(rom.to_path_buf());
    let (saves, states) = (opts.save_dir.join("mock"), opts.state_dir.join("mock"));
    let mut request = identity_request_for(&spec, &saves, &states);
    request.scope = opts.core_save_scope;
    let identity = resolve_game_identity(&request).unwrap();
    Emulator::load_content_as(core, spec, identity, opts)
}

fn fingerprints(emu: &mut Emulator, n: usize) -> Vec<u64> {
    let mut audio = CollectSink::default();
    (0..n)
        .map(|_| {
            emu.run_frame(&mut NullInput, &mut audio).unwrap();
            emu.frame().fingerprint()
        })
        .collect()
}

/// Body of the child process (ignored: only the parent tests start it, with `CHILD_ENV` set).
#[test]
#[ignore = "child of the path-only tests"]
fn child_load_zip_path_only() {
    let Ok(root) = std::env::var(CHILD_ENV) else {
        return;
    };
    let root = PathBuf::from(root);
    let core = mock_core::build(Variant::Default);
    let plain = root.join("plain.bin");
    let zip = root.join("Zipped (World).zip");
    let reference = {
        let mut emu = launch(&core, &plain, &root).expect("the plain file loads");
        fingerprints(&mut emu, 5)
    };
    let before = content_temp_dirs();
    let mut emu = launch(&core, &zip, &root).expect("the zipped entry loads");
    let created: Vec<_> = content_temp_dirs().difference(&before).cloned().collect();
    assert_eq!(
        fingerprints(&mut emu, 5),
        reference,
        "the core received the entry"
    );
    assert_eq!(
        created.len(),
        1,
        "one private temporary folder: {created:?}"
    );
    assert!(created[0].exists());
    drop(emu);
    assert!(
        created.iter().all(|d| !d.exists()),
        "temporary folder left after close: {created:?}"
    );
    println!("CHILD-OK");
}

/// Runs the child; returns (success, stdout+stderr, signal-or-code description).
fn run_child(name: &str, env: &[(&str, &str)]) -> (bool, String) {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    fs::write(base.join("plain.bin"), ROM).unwrap();
    fs::write(base.join("Zipped (World).zip"), build_zip("inner.bin", ROM)).unwrap();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--ignored",
        "--exact",
        name,
        "--nocapture",
        "--test-threads=1",
    ])
    .env(CHILD_ENV, &base)
    .env("MOCK_PATH_ONLY", "1");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    let text = format!(
        "status {:?}\n{}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success() && text.contains("CHILD-OK"), text)
}

/// A zipped game must reach a path-only core with the entry's content, without ever aborting the process, and
/// the private folder holding the extracted entry is removed on close (the entry is extracted to a real file).
#[test]
fn zip_entry_reaches_a_path_only_core_and_its_folder_is_removed_on_close() {
    let _guard = lock();
    let (ok, text) = run_child("child_load_zip_path_only", &[]);
    assert!(ok, "child failed:\n{text}");
}

/// The mock itself: a path that cannot be opened makes it `abort()` (SIGABRT), which is what the zip test above
/// guards against. The child talks to the core directly, so nothing fails before the core is reached.
#[test]
fn path_only_mock_aborts_on_a_missing_path() {
    use std::os::unix::process::ExitStatusExt;
    let _guard = lock();
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "child_missing_path",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, &base)
        .env("MOCK_PATH_ONLY", "1")
        .output()
        .unwrap();
    assert_eq!(out.status.signal(), Some(libc::SIGABRT), "{:?}", out.status);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("CHILD-OK"));
}

#[test]
#[ignore = "child of path_only_mock_aborts_on_a_missing_path"]
fn child_missing_path() {
    let Ok(root) = std::env::var(CHILD_ENV) else {
        return;
    };
    let root = PathBuf::from(root);
    let cfg = core_config(&root);
    let mut core = emu_libretro::Core::load(&mock_core::build(Variant::Default), cfg).unwrap();
    // A virtual path that does not exist, as `emu-runtime` once passed for a zip entry.
    let _ = core.load_game_from(emu_libretro::GameSource::Memory {
        path: root.join("missing.bin"),
        data: ROM.to_vec(),
    });
    println!("CHILD-OK");
}

fn core_config(root: &Path) -> emu_libretro::CoreConfig {
    for d in ["saves", "system"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    emu_libretro::CoreConfig {
        system_dir: root.join("system"),
        save_dir: root.join("saves"),
        assets_dir: root.join("assets"),
        variables: Vec::new(),
        provide_vfs: false,
        copy_dir: None,
        fastforward_override: false,
        variable_state_size: false,
    }
}

// ---- Defect 2: button names ----

fn set_env(vars: &[(&str, &str)]) {
    for name in [
        "MOCK_PATH_ONLY",
        "MOCK_HANDY_DESCRIPTORS",
        "MOCK_DESCRIPTORS",
    ] {
        // SAFETY: tests are serialised by `LOCK`; no other thread touches the environment meanwhile.
        unsafe { std::env::remove_var(name) };
    }
    for (k, v) in vars {
        // SAFETY: as above.
        unsafe { std::env::set_var(k, v) };
    }
}

fn announced(emu: &Emulator) -> Vec<(u32, String)> {
    emu.input_descriptors()
        .iter()
        .filter(|d| d.port == 0 && d.device == 1)
        .map(|d| (d.id, d.description.clone()))
        .collect()
}

fn assert_handy_names(names: &[(u32, String)]) {
    let name = |id: u32| {
        names
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, n)| n.as_str())
    };
    assert_eq!(names.len(), 10, "{names:?}");
    assert_eq!(name(10), Some("Option 1"), "L: {names:?}");
    assert_eq!(name(11), Some("Option 2"), "R: {names:?}");
    assert_eq!(name(3), Some("Pause"), "Start: {names:?}");
    assert_eq!(name(2), Some("Rotate screen"), "Select: {names:?}");
    assert_eq!(name(8), Some("A"), "{names:?}");
    assert_eq!(name(0), Some("B"), "{names:?}");
}

fn loaded_names(root: &Path) -> Vec<(u32, String)> {
    let core = mock_core::build(Variant::Default);
    fs::write(root.join("game.bin"), ROM).unwrap();
    let emu = launch(&core, &root.join("game.bin"), root).unwrap();
    announced(&emu)
}

#[test]
fn handy_descriptors_are_announced_after_a_launch_like_the_app() {
    let _guard = lock();
    set_env(&[("MOCK_HANDY_DESCRIPTORS", "1")]);
    let root = tempfile::tempdir().unwrap();
    assert_handy_names(&loaded_names(root.path()));
}

/// The suspected cause: another `Core` of the same thread (a probe: load, `retro_load_game`, unload) before the
/// launch must not erase what the next core declares.
#[test]
fn handy_descriptors_survive_a_probe_core_loaded_before() {
    let _guard = lock();
    set_env(&[("MOCK_HANDY_DESCRIPTORS", "1")]);
    let root = tempfile::tempdir().unwrap();
    {
        let core = mock_core::build(Variant::Default);
        let cfg = emu_libretro::CoreConfig {
            system_dir: root.path().join("system"),
            save_dir: root.path().join("saves"),
            assets_dir: root.path().join("assets"),
            variables: Vec::new(),
            provide_vfs: false,
            copy_dir: None,
            fastforward_override: false,
            variable_state_size: false,
        };
        fs::create_dir_all(root.path().join("saves")).unwrap();
        fs::write(root.path().join("probe.bin"), ROM).unwrap();
        let mut probe = emu_libretro::Core::load(&core, cfg).unwrap();
        probe.load_game(&root.path().join("probe.bin")).unwrap();
        probe.unload_game();
    }
    assert_handy_names(&loaded_names(root.path()));
}

/// Same, with a second launch of the same core after the first session was closed (re-launch from the library).
#[test]
fn handy_descriptors_survive_a_previous_session() {
    let _guard = lock();
    set_env(&[("MOCK_HANDY_DESCRIPTORS", "1")]);
    let root = tempfile::tempdir().unwrap();
    assert_handy_names(&loaded_names(root.path()));
    assert_handy_names(&loaded_names(root.path()));
}
