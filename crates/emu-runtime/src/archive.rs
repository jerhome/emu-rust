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

/// Why an archive could not be extracted. Messages in French, worded as in the scan report, never with a path.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ArchiveError {
    /// Not an error for the user: see [`crate::RuntimeError::is_cancelled`].
    #[error("extraction annulée")]
    Cancelled,
    /// Another `.7z` was still being decoded after a short wait, where the wait cannot be cancelled.
    #[error("analyse d'une autre archive en cours, réessayez dans un instant")]
    Busy,
    #[error("archive chiffrée : emu-rust n'ouvre pas les archives à mot de passe")]
    Encrypted,
    /// Name of the method.
    #[error("compression non prise en charge : {0}")]
    UnsupportedMethod(String),
    /// Above [`MAX_7Z_DECODER_KIB`].
    #[error("archive trop gourmande en mémoire : plus de 256 Mio pour la décompresser")]
    TooMuchMemory,
    /// Archive file above [`MAX_ARCHIVE_FILE_BYTES`].
    #[error("archive trop grosse")]
    FileTooLarge,
    /// Declared size of the wanted entries, or of what a solid archive makes decode before them.
    #[error("archive trop grosse : son contenu décompressé dépasse la limite")]
    ContentTooLarge,
    /// Above [`MAX_7Z_ENTRIES`].
    #[error("archive illisible : trop d'entrées")]
    TooManyEntries,
    /// Above [`MAX_7Z_HEADER_KIB`].
    #[error("archive trop grosse : sa liste de fichiers demande trop de mémoire")]
    HeaderTooLarge,
    /// [`MAX_7Z_LIST_TIME`] passed.
    #[error("archive trop grosse : sa liste de fichiers est trop longue à lire")]
    ListTooLong,
    /// The archive kept changing while it was being converted.
    #[error("archive modifiée pendant la conversion : réessayez")]
    Changed,
    /// Wrong CRC32, malformed data or a caught panic of the decoder.
    #[error("archive abîmée")]
    Corrupt,
    /// No entry has an extension the core accepts.
    #[error("aucun fichier de l'archive n'est accepté par le core")]
    NoContent,
    #[error("disque plein pendant l'extraction : libérez de la place puis relancez")]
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
