//! How a path is written for the core.
//!
//! applewin splits the paths it is given on `/` only (`parentOf`, `uniqueCopyName`, `stemOf`, source 27fb3fb): on Windows, the
//! folder of `C:\...\Game.m3u` is empty for it, and the disks of the playlist are looked for at the root of the drive.

use std::borrow::Cow;
use std::path::Path;

/// Cores that only know `/`, even on Windows.
const SLASH_ONLY: &[&str] = &["applewin"];

/// Longest path of the Windows calls without the verbatim prefix, NUL excluded.
const MAX_PLAIN_PATH: usize = 259;

/// The path to give to core `core_id`. Unchanged but on Windows for the cores of [`SLASH_ONLY`].
pub(crate) fn for_core<'p>(core_id: &str, path: &'p Path) -> Cow<'p, Path> {
    if !cfg!(windows) || !SLASH_ONLY.contains(&core_id) {
        return Cow::Borrowed(path);
    }
    path.to_str()
        .and_then(with_slashes)
        .map_or(Cow::Borrowed(path), |given| Cow::Owned(given.into()))
}

/// The Windows path `path` written with `/`. `None`: it must stay as it is, for it would lead elsewhere.
pub(super) fn with_slashes(path: &str) -> Option<String> {
    let plain = match path.strip_prefix(r"\\?\") {
        Some(rest) => Cow::Owned(without_prefix(rest)?),
        None if path.starts_with(r"\\.\") || path.starts_with(r"\??\") => return None,
        None => Cow::Borrowed(path),
    };
    Some(plain.replace('\\', "/"))
}

/// The ordinary form of a verbatim path, given without its prefix. `None` when Windows would read it otherwise.
fn without_prefix(rest: &str) -> Option<String> {
    let (plain, names) = if let Some(share) = rest.strip_prefix(r"UNC\") {
        (format!(r"\\{share}"), share)
    } else {
        let names = rest.get(1..)?.strip_prefix(r":\")?;
        if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        (rest.to_owned(), names)
    };
    let same = plain.encode_utf16().count() <= MAX_PLAIN_PATH && names.split('\\').all(is_literal);
    same.then_some(plain)
}

/// Whether a name of a verbatim path means the same in an ordinary one.
fn is_literal(name: &str) -> bool {
    let device = name.split(['.', ':']).next().unwrap_or(name);
    let device = device.trim_end().to_uppercase();
    let numbered = ["COM", "LPT"].iter().any(|kind| {
        device
            .strip_prefix(kind)
            .is_some_and(|n| n.chars().count() == 1 && n.contains(|c: char| c.is_numeric()))
    });
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', ':'])
        && !numbered
        && !["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&device.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_paths_are_written_with_slashes() {
        for (path, given) in [
            (
                r"C:\saves\Game.disks\Game.m3u",
                "C:/saves/Game.disks/Game.m3u",
            ),
            (r"D:/data\applewin\Foo.dsk", "D:/data/applewin/Foo.dsk"),
            (r"\\srv\share\Foo.dsk", "//srv/share/Foo.dsk"),
            (r"\\?\C:\Users\Jérôme\Foo.dsk", "C:/Users/Jérôme/Foo.dsk"),
            (r"\\?\UNC\srv\share\Foo.dsk", "//srv/share/Foo.dsk"),
            (r"\\?\C:\Console\COM10.dsk", "C:/Console/COM10.dsk"),
        ] {
            assert_eq!(with_slashes(path).as_deref(), Some(given), "{path}");
        }
    }

    #[test]
    fn a_verbatim_path_that_would_change_its_meaning_stays() {
        let long = format!(r"\\?\C:\{}\Foo.dsk", "a".repeat(250));
        for path in [
            long.as_str(),
            r"\\?\C:\saves.\Foo.dsk",
            r"\\?\C:\saves \Foo.dsk",
            r"\\?\C:\saves\..\Foo.dsk",
            r"\\?\C:\saves\a/b.dsk",
            r"\\?\C:\saves\nul.dsk",
            r"\\?\C:\saves\COM1 .dsk",
            r"\\?\C:\saves\LPT².dsk",
            r"\\?\Volume{0123}\Foo.dsk",
            r"\\?\é:\Foo.dsk",
            r"\\.\C:\Foo.dsk",
        ] {
            assert_eq!(with_slashes(path), None, "{path}");
        }
    }

    #[test]
    fn only_applewin_on_windows_is_concerned() {
        let path = Path::new(r"C:\saves\Game.disks\Game.m3u");
        let applewin = for_core("applewin", path);
        if cfg!(windows) {
            assert_eq!(applewin.to_str(), Some("C:/saves/Game.disks/Game.m3u"));
            // What the core reports is still found among our paths.
            assert_eq!(&*applewin, path);
        } else {
            assert_eq!(applewin.as_os_str(), path.as_os_str());
        }
        for core in ["px68k", "vice_x64", "puae", "hatari"] {
            assert_eq!(for_core(core, path).as_os_str(), path.as_os_str());
        }
    }
}
