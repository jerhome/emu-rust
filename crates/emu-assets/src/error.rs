use std::path::PathBuf;
use std::time::Duration;

/// Never contains a URL, a header or a response body: they may carry credentials (ScreenScraper puts them in the
/// query string). Messages are user-facing French.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AssetError {
    /// DNS, connection, TLS or timeout (`reqwest::Error::without_url`).
    #[error("réseau : {0}")]
    Network(String),
    #[error("réponse HTTP {status}")]
    Http { status: u16 },
    #[error("réponse trop volumineuse (limite {limit} octets)")]
    TooLarge { limit: u64 },
    /// Wrong or missing credentials (the source is disabled for the session).
    #[error("identifiants refusés")]
    Unauthorized,
    /// Quota or rate limit reached; `retry_after` when the server said so.
    #[error("quota atteint")]
    Quota { retry_after: Option<Duration> },
    #[error("réponse invalide : {0}")]
    InvalidResponse(String),
    #[error("image invalide : {0}")]
    InvalidImage(String),
    /// Only `https://` (and `http://127.0.0.1` when `HttpConfig::allow_loopback_http`).
    #[error("adresse refusée")]
    UrlRefused,
    /// Stopped through a `CancelToken`; partial data is discarded, nothing is written.
    #[error("annulé")]
    Cancelled,
    /// `CoverChain`: no source could be asked (none configured, or all refused their credentials).
    #[error("aucune source de jaquettes disponible")]
    NoSource,
    /// A cover source answered only 404 many times in a row, witness covers included: judged down for the session.
    /// The result is inconclusive (nothing must be recorded as « absent »); no URL.
    #[error("source de jaquettes en panne")]
    SourceBroken,
    /// Nothing was proven about a cover (witness cover unreadable, search time spent): nothing must be recorded as
    /// « absent », and it says nothing against the source.
    #[error("cover search not concluded")]
    Inconclusive,
    #[error("{path} : {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl AssetError {
    /// Worth retrying after a delay (ADR 0013: network errors, timeouts, 5xx). Never `Cancelled`, size limits,
    /// refused URLs or 4xx.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::Http { status } => (500..600).contains(status),
            _ => false,
        }
    }
}

/// A path as shown to the user: relative to `root` when under it, else its file name; never a prefix such as
/// `C:\` or `/home/...` (no absolute path in a message).
pub(crate) fn relative_to_root(path: PathBuf, root: &std::path::Path) -> PathBuf {
    if let Ok(rel) = path.strip_prefix(root) {
        return if rel.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            rel.to_path_buf()
        };
    }
    if path.is_absolute() || path.has_root() {
        return path
            .file_name()
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
    }
    path
}

impl AssetError {
    /// The same error with its path (if any) shown relative to `root` (see [`relative_to_root`]).
    #[must_use]
    pub fn relative_to(self, root: &std::path::Path) -> Self {
        match self {
            Self::Io { path, source } => Self::Io {
                path: relative_to_root(path, root),
                source,
            },
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_path_is_shown_relative_to_the_root_or_by_its_file_name() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("emu-root");
        let inside = root.join("cores").join("a.so");
        let outside = tmp.path().join("other").join("b.so");
        let err = |p: PathBuf| AssetError::Io {
            path: p,
            source: std::io::Error::other("boom"),
        };
        let shown = err(inside).relative_to(&root).to_string();
        assert_eq!(
            shown,
            format!("{} : boom", Path::new("cores").join("a.so").display())
        );
        assert_eq!(err(outside).relative_to(&root).to_string(), "b.so : boom");
        assert_eq!(err(root.clone()).relative_to(&root).to_string(), ". : boom");
    }

    #[test]
    fn a_filesystem_root_has_a_readable_fallback_name() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("emu-root");
        let fs_root = tmp.path().ancestors().last().unwrap().to_path_buf();
        let shown = AssetError::Io {
            path: fs_root,
            source: std::io::Error::other("boom"),
        }
        .relative_to(&root)
        .to_string();
        assert_eq!(shown, ". : boom");
    }

    #[test]
    fn core_and_bios_errors_hide_absolute_paths_too() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("emu-root");
        let far = tmp.path().join("elsewhere").join("x.rom");
        let core = crate::cores::CoreError::Io {
            path: far.clone(),
            source: std::io::Error::other("boom"),
        }
        .relative_to(&root);
        assert_eq!(core.to_string(), "x.rom : boom");
        let bios = crate::bios::BiosError::UserFileExists(far).relative_to(&root);
        assert!(!bios.to_string().contains("elsewhere"), "{bios}");
    }
}
