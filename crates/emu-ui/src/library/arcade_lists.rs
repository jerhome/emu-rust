//! Download of the arcade lists (design v8.5 section 3): both as soon as the arcade machine exists, to
//! `<database>/arcade/<core>.xml`.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use emu_assets::http::{HttpClient, HttpConfig};
use emu_assets::{AssetError, DatDownload, download_dat, file_url};
use emu_library::{ARCADE_SOURCES, ArcadeList, ArcadeSource};

use super::text;
use super::worker::{DatDownloadTask, DatProgress, DatSummary, ListCount, Notify, Task};
use crate::lang::Message;

/// Longest ETag read back.
const MAX_ETAG: u64 = 256;

/// « Mettre à jour les listes », and what follows the addition of the arcade machine or of one of its cores.
/// Nothing but the scan that follows waits for it: the catalog is not held.
pub(crate) fn spawn_list_download(
    dir: PathBuf,
    base_url: String,
    http: HttpConfig,
    notify: Notify,
) -> DatDownloadTask {
    Task::spawn("arcade-lists", notify, move |cancel, progress| {
        let client = HttpClient::new(http).map_err(|e| e.to_string())?;
        let mut summary = DatSummary {
            lists_only: true,
            ..DatSummary::default()
        };
        fetch_lists(&client, &base_url, &dir, cancel, &mut summary, progress);
        Ok(summary)
    })
}

/// The lists of every core emu-rust reads one of, added to `summary`. `repo_root`: libretro-database.
pub(crate) fn fetch_lists(
    client: &HttpClient,
    repo_root: &str,
    dir: &Path,
    cancel: &AtomicBool,
    summary: &mut DatSummary,
    progress: &mut dyn FnMut(DatProgress),
) {
    let mut network_errors = 0;
    let mut count = ListCount::default();
    for (done, source) in ARCADE_SOURCES.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let label = format!("Arcade ({})", source.core);
        progress(DatProgress {
            done,
            total: ARCADE_SOURCES.len(),
            system: label,
        });
        match fetch_list(client, repo_root, dir, source) {
            Ok(true) => count.updated += 1,
            Ok(false) => count.unchanged += 1,
            Err(Failed { why, network }) => {
                summary
                    .failed
                    .push((format!("Arcade ({})", source.core), why));
                network_errors += usize::from(network);
            }
        }
    }
    summary.offline |= network_errors == ARCADE_SOURCES.len();
    summary.scan_due |= count.updated + count.unchanged > 0;
    summary.lists = Some(count);
}

struct Failed {
    why: Message,
    network: bool,
}

impl From<AssetError> for Failed {
    fn from(e: AssetError) -> Self {
        Self {
            why: Message::same(e.to_string()),
            network: e.is_transient(),
        }
    }
}

fn disk(e: &std::io::Error) -> Failed {
    Failed {
        why: Message::same(e.to_string()),
        network: false,
    }
}

/// `true`: replaced; `false`: unchanged. The list in place is only replaced by one with games: the sign-in page
/// of a network is not one.
fn fetch_list(
    client: &HttpClient,
    repo_root: &str,
    dir: &Path,
    source: &ArcadeSource,
) -> Result<bool, Failed> {
    fs::create_dir_all(dir).map_err(|e| disk(&e))?;
    let dest = dir.join(source.list_file());
    let fresh = dir.join(format!("{}.new", source.list_file()));
    let etag_file = dir.join(format!("{}.etag", source.core));
    match fs::remove_file(&fresh) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(disk(&e)),
        _ => {}
    }
    // `download_dat` sends the ETag only when its destination is there.
    let mut etag = None;
    if dest.is_file() {
        fs::copy(&dest, &fresh).map_err(|e| disk(&e))?;
        etag = read_etag(&etag_file);
    }
    let url = file_url(&format!("{repo_root}{}", source.repo_dir), source.file);
    let answer = download_dat(client, &url, &fresh, etag.as_deref());
    let kept = match answer {
        Ok(DatDownload::NotModified) => Ok(false),
        Ok(DatDownload::Updated { etag, .. }) => match ArcadeList::load(&fresh) {
            Ok(_) => fs::rename(&fresh, &dest).map_err(|e| disk(&e)).map(|()| {
                // Written after the list: a lost ETag only costs one download.
                let written = match etag {
                    Some(etag) => fs::write(&etag_file, etag),
                    None => fs::remove_file(&etag_file),
                };
                if let Err(e) = written {
                    tracing::debug!("arcade list: ETag not saved: {e}");
                }
                true
            }),
            Err(e) => {
                tracing::warn!("arcade list of {}: {e}", source.core);
                Err(Failed {
                    why: text::LIST_NOT_A_LIST.into(),
                    network: false,
                })
            }
        },
        Err(e) => Err(e.into()),
    };
    // Gone already when it replaced the list.
    let _ = fs::remove_file(&fresh);
    kept
}

fn read_etag(path: &Path) -> Option<String> {
    let mut etag = String::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_ETAG)
        .read_to_string(&mut etag)
        .ok()?;
    (!etag.is_empty() && !etag.chars().any(char::is_control)).then_some(etag)
}
