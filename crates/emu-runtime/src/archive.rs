//! Bounds and errors of the `.7z` extraction (ADR 0027, design v8.1 §2.1).

use std::io;
use std::time::Duration;

// Same names and values as `emu_library::archive`: the crate graph forbids sharing them, a test of `emu-ui` compares.

/// Largest `.7z` file read.
pub const MAX_ARCHIVE_FILE_BYTES: u64 = 1 << 30;
/// Entries of one archive, folders included.
pub const MAX_7Z_ENTRIES: usize = 4096;
/// Header of a `.7z` and the structures read from it, together.
pub const MAX_7Z_HEADER_KIB: usize = 24_576;
/// Time to list a `.7z`: the memory bound does not limit it.
pub const MAX_7Z_LIST_TIME: Duration = Duration::from_secs(10);
/// Dictionaries and models of one block, together: 256 MiB, plus 8 MiB for the small streams beside them.
pub const MAX_7Z_DECODER_KIB: usize = 270_336;
/// Coders of one block (BCJ2 with its three compressors takes four).
pub const MAX_7Z_CODERS: usize = 4;

/// Why an archive could not be extracted. Messages in English, worded as in the scan report, never with a path.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ArchiveError {
    /// Not an error for the user: see [`crate::RuntimeError::is_cancelled`].
    #[error("extraction canceled")]
    Cancelled,
    /// Another `.7z` was still being decoded after a short wait, where the wait cannot be cancelled.
    #[error("another archive is being read, try again in a moment")]
    Busy,
    #[error("encrypted archive: emu-rust does not open password-protected archives")]
    Encrypted,
    /// Name of the method.
    #[error("unsupported compression: {0}")]
    UnsupportedMethod(String),
    /// Above [`MAX_7Z_DECODER_KIB`].
    #[error("archive needs too much memory: more than 256 MiB to decompress it")]
    TooMuchMemory,
    /// Archive file above [`MAX_ARCHIVE_FILE_BYTES`].
    #[error("archive too large")]
    FileTooLarge,
    /// Declared size of the wanted entries, or of what a solid archive makes decode before them.
    #[error("archive too large: its decompressed contents exceed the limit")]
    ContentTooLarge,
    /// Above [`MAX_7Z_ENTRIES`].
    #[error("unreadable archive: too many entries")]
    TooManyEntries,
    /// Above [`MAX_7Z_HEADER_KIB`].
    #[error("archive too large: its file list needs too much memory")]
    HeaderTooLarge,
    /// [`MAX_7Z_LIST_TIME`] passed.
    #[error("archive too large: its file list takes too long to read")]
    ListTooLong,
    /// The archive kept changing while it was being converted.
    #[error("archive changed during the conversion: try again")]
    Changed,
    /// Wrong CRC32, malformed data or a caught panic of the decoder.
    #[error("damaged archive")]
    Corrupt,
    /// No entry has an extension the core accepts.
    #[error("no file in the archive is accepted by the core")]
    NoContent,
    #[error("disk full during extraction: free some space and launch again")]
    DiskFull,
    /// Shown as is: must not carry a path (the errors of `tempfile` do).
    #[error("{0}")]
    Io(#[source] io::Error),
}

impl ArchiveError {
    /// Says nothing lasting about the archive, which the next try may read: nothing else must be done with it meanwhile,
    /// such as handing it over whole to the core or asking the user to replace it.
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            Self::Cancelled
                | Self::Busy
                | Self::ListTooLong
                | Self::Changed
                | Self::DiskFull
                | Self::Io(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_may_pass_is_transient() {
        use ArchiveError as E;
        let io = E::Io(io::ErrorKind::TimedOut.into());
        for e in [
            E::Cancelled,
            E::Busy,
            E::ListTooLong,
            E::Changed,
            E::DiskFull,
            io,
        ] {
            assert!(e.is_transient(), "{e}");
        }
        for e in [
            E::Encrypted,
            E::UnsupportedMethod("x".into()),
            E::TooMuchMemory,
            E::FileTooLarge,
            E::ContentTooLarge,
            E::TooManyEntries,
            E::HeaderTooLarge,
            E::Corrupt,
            E::NoContent,
        ] {
            assert!(!e.is_transient(), "{e}");
        }
    }
}
