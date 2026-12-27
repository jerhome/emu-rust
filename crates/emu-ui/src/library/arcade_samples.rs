//! Separate sounds of the arcade games (design v8.5 section 12): where each core reads them, and the copy of the
//! archive the user provides.

use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _};
use std::path::{Path, PathBuf};

use emu_assets::cores::CoreId;
use emu_library::archive::list_entries;

/// Largest archive of sounds copied.
pub(crate) const MAX_SAMPLES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SamplesError {
    WrongName { expected: String },
    NotAnArchive,
    TooLarge,
    Exists,
    Io(String),
}

/// `system/<core>/samples/<samples>.zip`. `None`: another core, or a name that is not that of a game.
pub(crate) fn samples_path(system_dir: &Path, core: &CoreId, samples: &str) -> Option<PathBuf> {
    let folder = match core.as_str() {
        "fbneo" => "fbneo",
        "mame2003_plus" => "mame2003-plus",
        _ => return None,
    };
    let byte = |b: u8| b.is_ascii_alphanumeric() || b"_-".contains(&b);
    if samples.is_empty() || !samples.bytes().all(byte) {
        return None;
    }
    let file = format!("{}.zip", samples.to_ascii_lowercase());
    Some(system_dir.join(folder).join("samples").join(file))
}

/// Copies `source` to `dest`, which only `replace` allows to exist. `source` is only read. Blocking.
pub(crate) fn add_samples(source: &Path, dest: &Path, replace: bool) -> Result<(), SamplesError> {
    add_within(source, dest, replace, MAX_SAMPLES)
}

/// [`add_samples`] with a smaller bound, for the tests.
pub(super) fn add_within(
    source: &Path,
    dest: &Path,
    replace: bool,
    max: u64,
) -> Result<(), SamplesError> {
    add_hooked(source, dest, replace, max, &|| {})
}

/// `before_copy`: what happens to `source` once it is checked, for the tests.
pub(super) fn add_hooked(
    source: &Path,
    dest: &Path,
    replace: bool,
    max: u64,
    before_copy: &dyn Fn(),
) -> Result<(), SamplesError> {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let expected = name(dest).unwrap_or_default();
    if !name(source).is_some_and(|n| n.eq_ignore_ascii_case(&expected)) {
        return Err(SamplesError::WrongName { expected });
    }
    let mut file = open_regular(source)?;
    let len = file.metadata().map_err(io_error)?.len();
    if len > max {
        return Err(SamplesError::TooLarge);
    }
    check_archive(source)?;
    if !replace && fs::symlink_metadata(dest).is_ok() {
        return Err(SamplesError::Exists);
    }
    file.rewind().map_err(io_error)?;
    before_copy();
    let folder = dest.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder).map_err(io_error)?;
    // The same at every start, so that a copy the program did not survive is found again; `.zip` for the reader.
    let temporary = folder.join(format!(".{expected}.emu-rust-partial.zip"));
    let _ = fs::remove_file(&temporary);
    let copied = copy_new(file, &temporary, max).and_then(|written| {
        if written != len {
            return Err(SamplesError::Io(
                "the file changed while it was read".into(),
            ));
        }
        check_archive(&temporary)?;
        fs::rename(&temporary, dest).map_err(io_error)
    });
    if copied.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    copied
}

fn io_error(error: io::Error) -> SamplesError {
    SamplesError::Io(error.to_string())
}

/// A `.zip` whose index can be read, with the bound on the entries of the reader of emu-library, checked before the
/// index is loaded.
fn check_archive(path: &Path) -> Result<(), SamplesError> {
    list_entries(path)
        .map(drop)
        .map_err(|_| SamplesError::NotAnArchive)
}

/// A regular file, not a link nor a pipe.
fn open_regular(path: &Path) -> Result<File, SamplesError> {
    let meta = fs::symlink_metadata(path).map_err(io_error)?;
    if !meta.file_type().is_file() {
        return Err(SamplesError::NotAnArchive);
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        // A pipe put there since must not block the task.
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(io_error)?;
    if !file.metadata().map_err(io_error)?.is_file() {
        return Err(SamplesError::NotAnArchive);
    }
    Ok(file)
}

/// The bytes copied.
fn copy_new(source: File, to: &Path, max: u64) -> Result<u64, SamplesError> {
    let mut out = File::create_new(to).map_err(io_error)?;
    // The source may grow meanwhile.
    let written = io::copy(&mut source.take(max + 1), &mut out).map_err(io_error)?;
    if written > max {
        return Err(SamplesError::TooLarge);
    }
    out.sync_all().map_err(io_error)?;
    Ok(written)
}
