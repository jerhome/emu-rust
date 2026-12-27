use std::path::PathBuf;

use crate::custom::DefinitionError;

/// Messages are user-facing English. They never quote file contents (DAT lines are reported by number only).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LibraryError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("library database: {0}")]
    Database(String),
    /// The file was written by a newer emu-rust: never modified.
    #[error("library database is at version {found} (this version handles up to {supported})")]
    NewerSchema { found: u32, supported: u32 },
    #[error("invalid DAT file (line {line}): {message}")]
    Dat { line: usize, message: String },
    #[error("{path}: file too large")]
    TooLarge { path: PathBuf },
    #[error("{path}: unreadable archive: {message}")]
    Archive { path: PathBuf, message: String },
    /// A list refused by `ArcadeList::load`; the message never quotes it.
    #[error("{path}: unusable arcade list: {message}")]
    ArcadeList { path: PathBuf, message: String },
    #[error("unknown system: {0}")]
    UnknownSystem(String),
    #[error("operation canceled")]
    Cancelled,
    /// 7.1 tidying: the OS lock of `<data>/rangement/lock` is held by another emu-rust.
    #[error("ROMs are already being organized in another emu-rust window")]
    TidyBusy,
    /// The journal was written for another ROM root: never replayed, nothing touched.
    #[error("{journal}: organizing journal of another ROM folder, ignored")]
    TidyRootMismatch { journal: PathBuf },
    /// `TidyPlan::choose_system`: unknown unit, unit without a choice, or a system it does not list.
    #[error("organizing: \"{system}\" is not a possible choice for item {unit}")]
    TidyChoice { unit: u32, system: String },
    /// Unreadable tidy journal: not a regular file, too large, or outside the grammar (English message, never its
    /// raw content). Only this case blocks until the user moves the file away (ADR 0023 §4.8, RV3). A failure to
    /// write a journal is an `Io` error.
    #[error("{path}: unreadable organizing journal: {message}")]
    Journal { path: PathBuf, message: String },
    /// A custom system definition refused by `validate_custom` (8.0, ADR 0025 §2); nothing was written.
    #[error("system definition: {0}")]
    Definition(DefinitionError),
    /// A readable journal whose state refuses the action (ADR 0023 §4.8, RV3). Nothing was touched.
    #[error("{journal}: {reason}")]
    TidyRefused {
        journal: PathBuf,
        reason: TidyRefusal,
    },
}

impl LibraryError {
    /// The same error with every path shown relative to `root` (the user-facing rule: never an absolute path in a
    /// message). A path outside `root`, or `root` itself, is reduced to its last component(s) under `root` or its
    /// file name; never a prefix such as `C:\` or `/home`.
    #[must_use]
    pub fn relative_to(self, root: &std::path::Path) -> Self {
        let rel = |p: PathBuf| -> PathBuf {
            if let Ok(r) = p.strip_prefix(root) {
                if r.as_os_str().is_empty() {
                    return PathBuf::from(".");
                }
                return r.to_path_buf();
            }
            if p.is_absolute() || p.has_root() {
                return p
                    .file_name()
                    .map_or_else(|| PathBuf::from("."), PathBuf::from);
            }
            p
        };
        match self {
            Self::Io { path, source } => Self::Io {
                path: rel(path),
                source,
            },
            Self::TooLarge { path } => Self::TooLarge { path: rel(path) },
            Self::Archive { path, message } => Self::Archive {
                path: rel(path),
                message,
            },
            Self::ArcadeList { path, message } => Self::ArcadeList {
                path: rel(path),
                message,
            },
            Self::TidyRootMismatch { journal } => Self::TidyRootMismatch {
                journal: rel(journal),
            },
            Self::Journal { path, message } => Self::Journal {
                path: rel(path),
                message,
            },
            Self::TidyRefused { journal, reason } => Self::TidyRefused {
                journal: rel(journal),
                reason,
            },
            other => other,
        }
    }
}

/// Why a readable tidy journal refuses an action ([`LibraryError::TidyRefused`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TidyRefusal {
    /// `apply_tidy`, `undo_tidy`: an interrupted run must first be recovered (`recover_tidy`).
    Interrupted,
    /// `undo_tidy`: no tidy run to undo.
    NothingToUndo,
    /// `undo_tidy`: only the newest journal can be undone.
    NotLatest,
    /// `undo_tidy`: the newest journal is already undone.
    AlreadyUndone,
    /// `mark_tidy_identities`: the journal is not closed (`E` or `U` missing).
    NotClosed,
    /// `mark_tidy_identities`: not a journal of this folder, or an empty one.
    UnknownJournal,
    /// A switch end is due: finish it first (`complete_switch`, design 8.0 §2.1).
    SwitchPending,
    /// The undo of this switch journal cannot bring everything back (ADR 0025 §10.5).
    SwitchNotReversible,
}

impl std::fmt::Display for TidyRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Interrupted => "an interrupted reorganization must be resumed first",
            Self::NothingToUndo => "no reorganization to undo",
            Self::NotLatest => "only the last reorganization can be undone",
            Self::AlreadyUndone => "this reorganization has already been undone",
            Self::NotClosed => "reorganization not finished",
            Self::UnknownJournal => "unknown organizing journal",
            Self::SwitchPending => "a system switch must be finished first",
            Self::SwitchNotReversible => "this switch cannot be fully undone",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filesystem_root_has_a_readable_fallback_name() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("emu-root");
        let fs_root = tmp.path().ancestors().last().unwrap().to_path_buf();
        let shown = LibraryError::Io {
            path: fs_root,
            source: std::io::Error::other("boom"),
        }
        .relative_to(&root)
        .to_string();
        assert_eq!(shown, ".: boom");
    }
}
