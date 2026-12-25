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

#[path = "../../../tests/support/env_guard.rs"]
mod env_guard;
#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;
#[path = "../../../tests/support/zip.rs"]
mod zip;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

use emu_runtime::{
    CollectSink, ContentSpec, Emulator, EmulatorOptions, NullInput, identity_request_for,
    resolve_game_identity,
};
use env_guard::EnvGuard;
use mock_core::Variant;
use test_dir::{TestDir, tmp_vars};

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
        ..EmulatorOptions::default()
    }
}

/// `emu-rust-content-*` folders of `tmp`, the temporary directory private to the child process (`TMPDIR` set by
/// `run_child`), so other test processes running at the same time cannot be counted.
fn content_temp_dirs(tmp: &Path) -> BTreeSet<PathBuf> {
    fs::read_dir(tmp)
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

/// Bodies of the child process (ignored: only the parent tests start them, with `CHILD_ENV` set).
#[test]
#[ignore = "child of the path-only tests"]
fn child_load_zip_path_only() {
    child_load_path_only("Zipped (World).zip");
}

#[test]
#[ignore = "child of the path-only tests"]
fn child_load_7z_path_only() {
    child_load_path_only("Packed (World).7z");
}

fn child_load_path_only(archive: &str) {
    let Ok(root) = std::env::var(CHILD_ENV) else {
        return;
    };
    let root = PathBuf::from(root);
    let core = mock_core::build(Variant::Default);
    let plain = root.join("plain.bin");
    let zip = root.join(archive);
    let reference = {
        let mut emu = launch(&core, &plain, &root).expect("the plain file loads");
        fingerprints(&mut emu, 5)
    };
    let tmp = root.join("private-tmp");
    let before = content_temp_dirs(&tmp);
    let mut emu = launch(&core, &zip, &root).expect("the zipped entry loads");
    let created: Vec<_> = content_temp_dirs(&tmp)
        .difference(&before)
        .cloned()
        .collect();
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

/// Re-executes this test binary on the ignored test `name`, with `MOCK_PATH_ONLY` plus `env` set, over a fresh
/// folder holding `plain.bin` and the game in a `.zip` and a `.7z`. Returns whether the child exited successfully and
/// printed `CHILD-OK`, and its status, stdout and stderr as text.
fn run_child(name: &str, env: &[(&str, &str)]) -> (bool, String) {
    let root = TestDir::new();
    let base = root.path();
    fs::write(base.join("plain.bin"), ROM).unwrap();
    let private_tmp = root.private_tmp();
    fs::write(
        base.join("Zipped (World).zip"),
        zip::build_zip("inner.bin", ROM),
    )
    .unwrap();
    fs::write(
        base.join("Packed (World).7z"),
        sevenz::write(sevenz::Method::Lzma2, true, &[("inner.bin", ROM)], &[]),
    )
    .unwrap();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--ignored",
        "--exact",
        name,
        "--nocapture",
        "--test-threads=1",
    ])
    .env(CHILD_ENV, base)
    .envs(tmp_vars(&private_tmp))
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

/// A game in a `.zip` or a `.7z` must reach a path-only core with the entry's content, without ever aborting the process, and
/// the private folder holding the extracted entry is removed on close (the entry is extracted to a real file).
#[test]
fn archived_entry_reaches_a_path_only_core_and_its_folder_is_removed_on_close() {
    let _guard = lock();
    for child in ["child_load_zip_path_only", "child_load_7z_path_only"] {
        let (ok, text) = run_child(child, &[]);
        assert!(ok, "{child} failed:\n{text}");
    }
}

/// The mock itself: a path that cannot be opened makes it `abort()` (SIGABRT), which is what the zip test above
/// guards against. The child talks to the core directly, so nothing fails before the core is reached.
#[test]
fn path_only_mock_aborts_on_a_missing_path() {
    use std::os::unix::process::ExitStatusExt;
    let _guard = lock();
    let root = TestDir::new();
    let base = root.path();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "child_missing_path",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, base)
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
    let _env = EnvGuard::set(&[("MOCK_HANDY_DESCRIPTORS", "1")]);
    let root = tempfile::tempdir().unwrap();
    assert_handy_names(&loaded_names(root.path()));
}

/// The suspected cause: another `Core` of the same thread (a probe: load, `retro_load_game`, unload) before the
/// launch must not erase what the next core declares.
#[test]
fn handy_descriptors_survive_a_probe_core_loaded_before() {
    let _guard = lock();
    let _env = EnvGuard::set(&[("MOCK_HANDY_DESCRIPTORS", "1")]);
    let root = tempfile::tempdir().unwrap();
    {
        let core = mock_core::build(Variant::Default);
        let cfg = core_config(root.path());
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
    let _env = EnvGuard::set(&[("MOCK_HANDY_DESCRIPTORS", "1")]);
    let root = tempfile::tempdir().unwrap();
    assert_handy_names(&loaded_names(root.path()));
    assert_handy_names(&loaded_names(root.path()));
}
