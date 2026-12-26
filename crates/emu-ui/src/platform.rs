//! Host platform facts: container detection and the "open the ROM folder" decision (design v3.0 §2.3, §4).
//! The decision is pure ([`plan_open_folder`]); [`open_folder`] adds the `opener::open` call. No shell is involved.

use std::path::{Path, PathBuf};

use emu_assets::cores::Platform;

/// Set to `1` by the Docker entrypoint: the app runs in a container, where a host file manager cannot be opened.
pub(crate) const CONTAINER_ENV: &str = "EMU_RUST_CONTAINER";
/// Optional host path of the ROM folder, shown as a hint when the app runs in a container.
pub(crate) const HOST_ROMS_ENV: &str = "EMU_HOST_ROMS_DIR";

pub(crate) fn running_in_container() -> bool {
    is_container(std::env::var(CONTAINER_ENV).ok().as_deref())
}

fn is_container(value: Option<&str>) -> bool {
    value == Some("1")
}

/// Host path hint from `EMU_HOST_ROMS_DIR` (empty = none).
pub(crate) fn host_roms_hint() -> Option<String> {
    clean_hint(std::env::var(HOST_ROMS_ENV).ok())
}

fn clean_hint(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderOutcome {
    Opened,
    /// Cannot open a file manager: show the path (and where it is on the host, if known).
    ShowPath {
        path: PathBuf,
        host_hint: Option<String>,
    },
}

/// What to do to "open the folder": try the system opener, or only show the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FolderPlan {
    TryOpen,
    ShowPath {
        path: PathBuf,
        host_hint: Option<String>,
    },
}

/// Container first (before any opener call, which would fail or open something unexpected): show the path.
pub(crate) fn plan_open_folder(
    path: &Path,
    in_container: bool,
    host_hint: Option<String>,
) -> FolderPlan {
    // Only an existing absolute directory is handed to the opener (never a relative path or a file).
    if in_container || !path.is_absolute() || !path.is_dir() {
        FolderPlan::ShowPath {
            path: path.to_owned(),
            host_hint,
        }
    } else {
        FolderPlan::TryOpen
    }
}

/// Who opens a folder: each has its own way to take one for a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Desktop {
    Windows,
    Mac,
    Linux,
}

const DESKTOP: Desktop = if cfg!(windows) {
    Desktop::Windows
} else if cfg!(target_os = "macos") {
    Desktop::Mac
} else {
    Desktop::Linux
};

/// What is given to the opener, so that it opens a folder whatever its name.
/// - Windows looks for `DOOM.EXE` or `DOOM.BAT` before the folder `DOOM`, unless the path ends with a separator. The
///   same on Linux: under WSL2, `opener` gives the path to Windows.
/// - macOS starts a folder `X.app`, and opens other packages with their application: a folder that may be one is shown
///   in its parent.
fn folder_to_open(folder: &Path, desktop: Desktop) -> PathBuf {
    let (separators, separator): (&[u8], _) = match desktop {
        Desktop::Windows => (br"\/", r"\"),
        Desktop::Linux => (b"/", "/"),
        Desktop::Mac => {
            let plain = folder.ancestors().find(|f| !may_be_package(f));
            return plain.unwrap_or(folder).to_owned();
        }
    };
    let mut path = folder.as_os_str().to_owned();
    let last = path.as_encoded_bytes().last();
    if !last.is_some_and(|b| separators.contains(b)) {
        path.push(separator);
    }
    path.into()
}

/// ASCII letters and digits after the last dot, a letter first: `X.app`, but neither `Dr. Mario` nor `Doom v1.9`.
fn may_be_package(folder: &Path) -> bool {
    let extension = folder.extension().and_then(|e| e.to_str());
    extension.is_some_and(|e| {
        e.starts_with(|c: char| c.is_ascii_alphabetic())
            && e.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

/// Opens `path` in the system file manager, or says where it is when that is impossible (container, no opener,
/// failure). May wait for the opener process: call it off the UI thread ([`spawn_open_folder`]).
pub fn open_folder(path: &Path) -> FolderOutcome {
    let (container, hint) = (running_in_container(), host_roms_hint());
    open_folder_with(path, DESKTOP, container, hint, |p| {
        opener::open(p).map_err(|e| e.to_string())
    })
}

/// [`open_folder`] with its inputs injected (tests): the opener is never called in a container.
fn open_folder_with(
    path: &Path,
    desktop: Desktop,
    in_container: bool,
    host_hint: Option<String>,
    open: impl FnOnce(&Path) -> Result<(), String>,
) -> FolderOutcome {
    match plan_open_folder(path, in_container, host_hint.clone()) {
        FolderPlan::ShowPath { path, host_hint } => FolderOutcome::ShowPath { path, host_hint },
        FolderPlan::TryOpen => {
            // A link to an application starts it too.
            let real = (desktop == Desktop::Mac).then(|| path.canonicalize().ok());
            let real = real.flatten().unwrap_or_else(|| path.to_owned());
            let opened = folder_to_open(&real, desktop);
            let Err(mut why) = open(&opened) else {
                return FolderOutcome::Opened;
            };
            // The opener may say the path again.
            for said in [path, &opened] {
                let name = crate::ui::text::shown_file_name(said);
                why = why.replace(&said.display().to_string(), &name);
            }
            tracing::warn!("cannot open the folder: {why}");
            FolderOutcome::ShowPath {
                path: path.to_owned(),
                host_hint,
            }
        }
    }
}

/// Runs [`open_folder`] on a worker thread; the receiver yields exactly one outcome (a failure to spawn the
/// thread yields the `ShowPath` fallback).
pub(crate) fn spawn_open_folder(path: PathBuf) -> std::sync::mpsc::Receiver<FolderOutcome> {
    let (tx, rx) = std::sync::mpsc::channel();
    let fallback = FolderOutcome::ShowPath {
        path: path.clone(),
        host_hint: host_roms_hint(),
    };
    let tx2 = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("open-folder".into())
        .spawn(move || {
            let _ = tx.send(open_folder(&path));
        });
    if spawned.is_err() {
        let _ = tx2.send(fallback);
    }
    rx
}

/// Current OS as a core-catalog platform; `None` on unsupported targets.
pub(crate) fn current_platform() -> Option<Platform> {
    Platform::current()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_only_for_exactly_one() {
        assert!(is_container(Some("1")));
        for v in [None, Some(""), Some("0"), Some("true"), Some("11")] {
            assert!(!is_container(v));
        }
    }

    #[test]
    fn hint_is_trimmed_and_empty_means_none() {
        assert_eq!(clean_hint(None), None);
        assert_eq!(clean_hint(Some("  ".into())), None);
        assert_eq!(
            clean_hint(Some(" C:\\Roms ".into())),
            Some("C:\\Roms".to_owned())
        );
    }

    #[test]
    fn container_never_tries_the_opener() {
        let p = Path::new("/data/roms");
        assert_eq!(
            plan_open_folder(p, true, Some("D:\\roms".into())),
            FolderPlan::ShowPath {
                path: p.to_owned(),
                host_hint: Some("D:\\roms".into())
            }
        );
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            plan_open_folder(dir.path(), false, None),
            FolderPlan::TryOpen
        );
    }

    #[test]
    fn opener_only_gets_an_existing_absolute_directory() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        std::fs::write(&file, "x").unwrap();
        for bad in [file, dir.path().join("missing"), PathBuf::from("relative")] {
            assert!(matches!(
                plan_open_folder(&bad, false, None),
                FolderPlan::ShowPath { .. }
            ));
        }
    }

    #[test]
    fn open_folder_outcomes() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path();
        let ok = open_folder_with(p, DESKTOP, false, None, |_| Ok(()));
        assert_eq!(ok, FolderOutcome::Opened);
        let failed = open_folder_with(p, DESKTOP, false, Some("h".into()), |_| Err("no".into()));
        assert_eq!(
            failed,
            FolderOutcome::ShowPath {
                path: p.to_owned(),
                host_hint: Some("h".into())
            }
        );
        let never = |_: &Path| panic!("opener called");
        let container = open_folder_with(p, DESKTOP, true, None, never);
        assert!(matches!(container, FolderOutcome::ShowPath { .. }));
        // Gone, or replaced by a file, since the button was drawn.
        let gone = p.join("DOOM");
        for file in [false, true] {
            if file {
                std::fs::write(&gone, "x").unwrap();
            }
            let outcome = open_folder_with(&gone, DESKTOP, false, None, never);
            let path = gone.clone();
            let host_hint = None;
            assert_eq!(outcome, FolderOutcome::ShowPath { path, host_hint });
        }
    }

    #[test]
    fn a_folder_is_never_taken_for_the_program_next_to_it() {
        use Desktop::{Linux, Mac, Windows};
        for (desktop, folder, opened) in [
            (Windows, r"C:\roms\dos\DOOM", r"C:\roms\dos\DOOM\"),
            (Windows, r"C:\roms\dos\DOOM.EXE", r"C:\roms\dos\DOOM.EXE\"),
            (Windows, r"C:\roms\", r"C:\roms\"),
            (Windows, "C:/roms/", "C:/roms/"),
            (Windows, r"C:\", r"C:\"),
            (Windows, r"\\nas\roms\DOOM", r"\\nas\roms\DOOM\"),
            // WSL2 gives it to Windows.
            (Linux, "/mnt/c/roms/DOOM", "/mnt/c/roms/DOOM/"),
            (Linux, "/roms/DOOM/", "/roms/DOOM/"),
            (Linux, "/", "/"),
            (Mac, "/roms/dos/DOOM", "/roms/dos/DOOM"),
            (Mac, "/roms/dos/DOOM.app", "/roms/dos"),
            (Mac, "/roms/dos/DOOM.APP/", "/roms/dos"),
            (Mac, "/roms/Old.bundle/DOOM.app", "/roms"),
            (Mac, "/roms/.hidden", "/roms/.hidden"),
            (Mac, "/roms/DOOM.pkg", "/roms"),
            (Mac, "/roms/DOOM.7z.x2", "/roms"),
            // A dot is not always before an extension.
            (Mac, "/roms/Dr. Mario", "/roms/Dr. Mario"),
            (Mac, "/roms/Doom v1.9", "/roms/Doom v1.9"),
            (Mac, "/roms v1.2/DOOM.app", "/roms v1.2"),
            (Mac, "/roms/Doom.", "/roms/Doom."),
            (Mac, "/roms/Doom.é", "/roms/Doom.é"),
            (Mac, "/roms/Super.Mario World", "/roms/Super.Mario World"),
            (Mac, "/", "/"),
        ] {
            let path = folder_to_open(Path::new(folder), desktop);
            // As texts: two paths are equal with or without the last separator.
            assert_eq!(path.to_str(), Some(opened), "{desktop:?} {folder}");
        }
    }

    #[test]
    fn the_opener_gets_the_prepared_folder_and_the_message_the_real_one() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("DOOM.app");
        std::fs::create_dir(&game).unwrap();
        for desktop in [Desktop::Windows, Desktop::Mac, Desktop::Linux] {
            let mut given = None;
            let outcome = open_folder_with(&game, desktop, false, None, |p| {
                given = Some(p.as_os_str().to_owned());
                Err("no".into())
            });
            let real = match desktop {
                Desktop::Mac => game.canonicalize().unwrap(),
                _ => game.clone(),
            };
            let expected = folder_to_open(&real, desktop);
            assert_eq!(given.as_deref(), Some(expected.as_os_str()));
            assert_ne!(expected.as_os_str(), game.as_os_str(), "{desktop:?}");
            let path = game.clone();
            let host_hint = None;
            assert_eq!(outcome, FolderOutcome::ShowPath { path, host_hint });
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_mac_application_does_not_start_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("DOOM.app")).unwrap();
        std::os::unix::fs::symlink(root.join("DOOM.app"), root.join("DOOM")).unwrap();
        let mut given = None;
        let link = root.join("DOOM");
        open_folder_with(&link, Desktop::Mac, false, None, |p| {
            given = Some(p.to_owned());
            Ok(())
        });
        assert_eq!(given, Some(root));
    }
}
