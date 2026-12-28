//! Room on the disk, looked at before a copy (design v8.6 §5.3): refused beforehand rather than stopped halfway.

use std::path::Path;

use crate::error::RuntimeError;

/// Kept free after a copy larger than [`SMALL_COPY`]; a smaller one only has to fit.
pub(crate) const COPY_SPACE_MARGIN: u64 = 200 << 20;
pub(crate) const SMALL_COPY: u64 = 16 << 20;

/// Free bytes for this user where `path` is (or its nearest existing parent). `None`: unknown.
pub(crate) fn free_space(path: &Path) -> Option<u64> {
    #[cfg(test)]
    if let Some(simulated) = SIMULATED.get() {
        return simulated;
    }
    let path = std::path::absolute(path).ok()?;
    available(path.ancestors().find(|p| p.exists())?)
}

/// [`RuntimeError::NotEnoughSpace`] when `copies` bytes do not fit where `path` is. Unknown room: the copy is tried.
pub(crate) fn check(path: &Path, copies: u64) -> Result<(), RuntimeError> {
    if copies == 0 {
        return Ok(());
    }
    let margin = if copies > SMALL_COPY {
        COPY_SPACE_MARGIN
    } else {
        0
    };
    let needed = copies.saturating_add(margin);
    match free_space(path) {
        Some(free) if free < needed => Err(RuntimeError::NotEnoughSpace {
            path: path.to_path_buf(),
            needed,
            free,
        }),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn available(dir: &Path) -> Option<u64> {
    let stat = rustix::fs::statvfs(dir).ok()?;
    Some(stat.f_bavail.saturating_mul(stat.f_frsize))
}

#[cfg(windows)]
fn available(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    // `join("")` ends the path with a separator, which the root of a network share needs.
    let mut wide: Vec<u16> = dir.join("").as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return None;
    }
    wide.push(0);
    let mut free = 0u64;
    // SAFETY: `wide` ends with a zero and `free` is a `u64`; both outlive the call. The other two pointers may be null.
    let done = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (done != 0).then_some(free)
}

#[cfg(test)]
thread_local! {
    /// Answer of [`free_space`] in this thread.
    pub(crate) static SIMULATED: std::cell::Cell<Option<Option<u64>>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_existing_folder_answers() {
        let tmp = tempfile::tempdir().unwrap();
        let here = free_space(tmp.path()).unwrap();
        assert!(here > 0);
        assert!(free_space(&tmp.path().join("not").join("yet")).is_some());
    }

    #[test]
    fn only_a_large_copy_keeps_a_margin() {
        let dir = Path::new("saves");
        let needed = |copies, free| {
            SIMULATED.set(Some(free));
            let result = check(dir, copies);
            SIMULATED.set(None);
            match result {
                Ok(()) => None,
                Err(RuntimeError::NotEnoughSpace { needed, .. }) => Some(needed),
                Err(e) => panic!("{e}"),
            }
        };
        assert_eq!(needed(SMALL_COPY, Some(SMALL_COPY)), None);
        assert_eq!(needed(SMALL_COPY, Some(SMALL_COPY - 1)), Some(SMALL_COPY));
        let large = SMALL_COPY + 1;
        let whole = large + COPY_SPACE_MARGIN;
        assert_eq!(needed(large, Some(whole - 1)), Some(whole));
        assert_eq!(needed(large, Some(whole)), None);
        assert_eq!(needed(large, None), None, "unknown");
        assert_eq!(needed(0, Some(0)), None, "nothing to copy");
    }
}
