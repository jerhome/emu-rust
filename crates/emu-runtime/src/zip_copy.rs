//! Copies handed to a DOS core in place of a `.7z` it does not read (ADR 0027, design v8.1 §3.3): the whole archive as a
//! stored `.zip`, in a folder of its own beside the snapshots of game folders.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::RuntimeError;

/// Sub-folder of `<cache_dir>/<core_id>/`: a game folder of the same name has its snapshot outside it.
const FOLDER: &str = "from-7z";

/// `<cache_core_dir>/from-7z/<save_name>.zip`, with `cache_core_dir` = `<cache_dir>/<core_id>` and `save_name` =
/// `GameIdentity::save_name`: the core names its `.pure.zip` after this file.
pub fn zip_copy_path(cache_core_dir: &Path, save_name: &str) -> PathBuf {
    cache_core_dir.join(FOLDER).join(format!("{save_name}.zip"))
}

/// Result of [`clear_zip_copies`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ZipCopiesCleared {
    pub removed: u64,
    /// Kept: another window is playing the game.
    pub in_use: u64,
}

/// « Vider le cache DOS », for the copies made from a `.7z`. The progress of the games is elsewhere and is not touched.
// TODO(#17): refuses as long as copies cannot be made.
pub fn clear_zip_copies(cache_core_dir: &Path) -> io::Result<ZipCopiesCleared> {
    match fs::symlink_metadata(cache_core_dir.join(FOLDER)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(ZipCopiesCleared::default()),
        Err(e) => Err(e),
        Ok(_) => Err(io::ErrorKind::Unsupported.into()),
    }
}

/// TODO(#17): the conversion.
pub(crate) fn not_supported_yet() -> RuntimeError {
    RuntimeError::InvalidMediaSet("a DOS game in a .7z cannot be converted yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_have_their_own_folder_named_after_the_saves() {
        let core = Path::new("cache").join("dosbox_pure");
        assert_eq!(
            zip_copy_path(&core, "Game (2)"),
            core.join("from-7z").join("Game (2).zip")
        );
        assert_ne!(
            zip_copy_path(&core, "Game"),
            crate::snapshot_path(&core, "Game")
        );
    }

    #[test]
    fn nothing_to_clear_without_copies() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            clear_zip_copies(tmp.path()).unwrap(),
            ZipCopiesCleared::default()
        );
    }
}
