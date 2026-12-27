use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RuntimeError {
    /// The core asks for hardware rendering (design 8.0 §2.4, ADR 0025 §8); the software frontend refuses it.
    #[error("the core needs hardware rendering ({0:?}), planned for 11.0")]
    HardwareRenderRequired(emu_libretro::HwRenderRequest),
    #[error(transparent)]
    Libretro(#[from] emu_libretro::LibretroError),
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("PNG encoding failed: {0}")]
    Png(String),
    #[error("OpenGL setup failed: {0}")]
    Gl(String),
    #[error("cannot read archive {path}: {message}")]
    Archive { path: PathBuf, message: String },
    /// No entry of the archive has an extension the core accepts.
    #[error("no loadable content in archive {0}")]
    NoContentInArchive(PathBuf),
    #[error("content {path} is too large ({size} bytes)")]
    ContentTooLarge { path: PathBuf, size: u64 },
    #[error("invalid save state slot {0}")]
    InvalidSlot(u8),
    #[error(transparent)]
    StateFile(#[from] crate::saves::StateFileError),
    /// A media set is empty, has more than `MAX_MEDIA_IMAGES` images or one that cannot be used. Never holds a folder.
    #[error("invalid disk set: {0}")]
    InvalidMediaSet(String),
    /// A working copy could not be completed for lack of space; the partial copy has been removed.
    #[error("disk full while writing {path}")]
    DiskFull { path: PathBuf },
    /// Checked before a copy: nothing was written. `needed` includes the margin kept free.
    #[error("not enough space for {path}: {needed} bytes needed, {free} free")]
    NotEnoughSpace {
        path: PathBuf,
        needed: u64,
        free: u64,
    },
    /// The image of [`crate::MultiDisc::One`] is not the one of `MediaRules::one_name`: the core accepts other files than
    /// its `.info` says, or an archive was replaced. Nothing was written.
    #[error("the chosen disk is no longer at its place in the game")]
    DiskChanged {
        /// Of all the images, in order. Untrusted text: clean it before display.
        names: Vec<String>,
    },
    /// The core's disk list is full: remove an added disk first.
    #[error("at most {max} disk images: remove an added disk first")]
    DiskListFull { max: usize },
    /// The running core registered no disk control interface.
    #[error("the core does not support disk swapping")]
    NoDiskControl,
    /// `Disks::forget_added` on the inserted disk: eject or insert another one first.
    #[error("the disk is inserted: eject it first")]
    DiskInserted,
    /// A removal outside what `remove_orphan_copies` / `forget_added` may delete (referenced copy, manifest,
    /// link, not a plain file name, folder that is not a `*.disks` of the core's save folder). Nothing deleted.
    #[error("refused to delete {path}: {reason}")]
    RemovalRefused { path: PathBuf, reason: String },
    /// Folder snapshot above `SnapshotLimits` (bytes, files or depth); nothing left behind.
    #[error("game folder too large for a snapshot (limit {limit})")]
    SnapshotTooLarge { limit: u64 },
    /// `snapshot_folder` cancelled; the temporary file has been removed.
    #[error("snapshot canceled")]
    SnapshotCancelled,
    /// A file name of a game folder cannot be stored in a zip entry (control character, empty component…).
    #[error("file name cannot be stored in a snapshot: {0}")]
    UnrepresentableName(PathBuf),
    /// `ContentSpec::Folder::start` is not an 8.3 `exe` / `com` / `bat` at the root of the folder.
    #[error("invalid start program: {0}")]
    InvalidStart(String),
    /// `MediaSet::launch` refused (design v5.0 §3.2): not printable ASCII, longer than 64, line break, `:` `|` `#`
    /// with `M3uLaunch::Program`, or a launch text for a core without `m3u_launch`. Never holds a folder.
    #[error("invalid launch command: {0}")]
    InvalidLaunch(String),
    /// [`crate::prepare_launch`] failed or was cancelled ([`Self::is_cancelled`]); nothing is left behind.
    /// `.zip` errors keep [`Self::Archive`], [`Self::NoContentInArchive`] and [`Self::ContentTooLarge`].
    #[error("{archive}: {source}")]
    Extraction {
        /// File name of the archive, never its path. Untrusted text: clean it before display.
        archive: String,
        #[source]
        source: crate::archive::ArchiveError,
    },
    /// The extensions of the loaded core differ from those given to [`crate::prepare_launch`]: it does not accept
    /// the prepared file.
    #[error("the core does not accept the prepared file {name}")]
    PreparedFileRefused {
        /// File name, never a path.
        name: String,
    },
    /// The working copy cannot be locked and [`crate::UnprotectedCopy::Refuse`] was given: ask the user, then call
    /// [`crate::prepare_launch`] again with [`crate::UnprotectedCopy::UseTemporary`]. The game has no copies yet.
    #[error("the working copy of the game cannot be protected")]
    UnprotectedCopy,
    /// Same as [`Self::UnprotectedCopy`] for a game whose floppies were already copied, with what it wrote on them: they
    /// are kept, but this session would not use them.
    #[error("the working copy of the game cannot be protected, and earlier copies exist")]
    UnprotectedSavedCopy,
    /// Savestates are refused in a session without protection ([`crate::Emulator::is_unprotected`]): a state may hold the
    /// path of the working copies, which the core would then write to. Its working copies cannot be reset either.
    #[error(
        "the working copies of this session are temporary: save states and reset are not available"
    )]
    UnprotectedSession,
    /// The state was made with other working copies than those of the session: started over since, in a folder moved
    /// since, or none on one side. The core would write to the files whose path the state holds. The game goes on
    /// untouched. Asked beforehand: [`crate::Emulator::state_work_dir`].
    #[error(
        "save state refused: it was made with other copies of the floppy disks (disks reset or saves folder moved since)"
    )]
    StateOfOtherWorkDir,
    /// The working copies of the game, or its extracted CD, are being made or deleted by another window; nothing was done.
    #[error("working copies of {game} in use by another window: try again")]
    WorkingCopiesInUse {
        /// `GameIdentity::save_name`; for a CD, name of the archive without its extension.
        game: String,
    },
    /// [`crate::delete_work_folder`]: no lock can be taken there (rights, network share), so a session of the game may be
    /// running; nothing was done.
    #[error("cannot check that the game is closed: locks do not work in the saves folder")]
    GameMayBeOpen,
    /// [`crate::reset_work_dir`], [`crate::delete_work_folder`]: the file a copy was made from is gone or not known, and
    /// this copy is not among those the player gave up; nothing was deleted.
    #[error("a copy of the folder may be the only one left")]
    LastCopy,
    /// The `.cue` of a CD in an archive cannot be used; nothing was kept.
    #[error("{archive}: {reason}")]
    DiscSheet {
        /// File name of the archive, never its path. Untrusted text: clean it before display.
        archive: String,
        /// English, without any path nor final full stop. It may hold a name written in the `.cue`: untrusted too.
        reason: String,
    },
    /// A copy made from a `.7z` (DOS), or a CD out of an archive, would not fit in the whole cache; nothing was decoded.
    #[error(
        "{archive}: once decompressed ({needed} bytes), it is larger than the cache ({limit} bytes); increase the cache in Settings"
    )]
    CacheTooSmall {
        /// File name of the archive, never its path. Untrusted text: clean it before display.
        archive: String,
        needed: u64,
        /// `PrepareOptions::archive_cache_bytes`.
        limit: u64,
    },
}

/// How a message or the log names a file: never with its folder.
pub(crate) fn file_name(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name().unwrap_or_default().to_string_lossy()
}

impl RuntimeError {
    /// For the log: no full path.
    pub(crate) fn without_path(&self) -> String {
        match self {
            Self::Io { source, .. } => source.to_string(),
            Self::Archive { message, .. } => format!("cannot read the archive: {message}"),
            Self::NoContentInArchive(_) => "no loadable content in the archive".into(),
            Self::ContentTooLarge { size, .. } => format!("content is too large ({size} bytes)"),
            Self::DiskFull { .. } => "disk full".into(),
            Self::NotEnoughSpace { needed, free, .. } => {
                format!("not enough space: {needed} bytes needed, {free} free")
            }
            Self::RemovalRefused { reason, .. } => format!("refused to delete: {reason}"),
            Self::UnrepresentableName(_) => "file name cannot be stored in a snapshot".into(),
            other => other.to_string(),
        }
    }

    /// The user cancelled a preparation or a folder snapshot: not an error to show.
    pub fn is_cancelled(&self) -> bool {
        matches!(
            self,
            Self::SnapshotCancelled
                | Self::Extraction {
                    source: crate::archive::ArchiveError::Cancelled,
                    ..
                }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_variant_logs_a_full_path() {
        let path = || PathBuf::from("private").join("Game.zip");
        let full = || std::io::Error::other("why");
        let errors = [
            RuntimeError::Io {
                path: path(),
                source: full(),
            },
            RuntimeError::Archive {
                path: path(),
                message: "why".into(),
            },
            RuntimeError::NoContentInArchive(path()),
            RuntimeError::ContentTooLarge {
                path: path(),
                size: 1,
            },
            RuntimeError::DiskFull { path: path() },
            RuntimeError::NotEnoughSpace {
                path: path(),
                needed: 2,
                free: 1,
            },
            RuntimeError::RemovalRefused {
                path: path(),
                reason: "why".into(),
            },
            RuntimeError::UnrepresentableName(path()),
        ];
        for error in errors {
            let text = error.without_path();
            assert!(!text.is_empty() && !text.contains("private"), "{text}");
        }
    }
}
