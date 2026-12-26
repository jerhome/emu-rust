//! Download of the arcade lists (design v8.5 section 3): both as soon as the arcade machine exists, to
//! `<database>/arcade/<core>.xml`.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use emu_assets::http::{HttpClient, HttpConfig};
use emu_assets::{AssetError, DatDownload, download_dat, file_url};
use emu_library::{ARCADE_SOURCES, ArcadeList, ArcadeSource};

use super::worker::{DatDownloadTask, DatProgress, DatSummary, Notify, Task};

/// Longest ETag read back.
const MAX_ETAG: u64 = 256;

/// A list was asked and answered since the last scan: the arcade games are to be read again.
static SCAN_DUE: AtomicBool = AtomicBool::new(false);

pub(crate) fn take_scan_due() -> bool {
    SCAN_DUE.swap(false, Ordering::SeqCst)
}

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
        let mut summary = DatSummary::default();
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
    let mut answered = false;
    for (done, source) in ARCADE_SOURCES.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let label = format!("Arcade ({})", source.core);
        progress(DatProgress {
            done,
            total: ARCADE_SOURCES.len(),
            system: label.clone(),
        });
        match fetch_list(client, repo_root, dir, source) {
            Ok(updated) => {
                answered = true;
                match updated {
                    Some(games) => summary.updated.push((label, games)),
                    None => summary.unchanged += 1,
                }
            }
            Err(Failed { why, network }) => {
                summary.failed.push((label, why));
                network_errors += usize::from(network);
            }
        }
    }
    summary.offline |= network_errors == ARCADE_SOURCES.len();
    if answered {
        SCAN_DUE.store(true, Ordering::SeqCst);
    }
}

struct Failed {
    why: String,
    network: bool,
}

impl From<AssetError> for Failed {
    fn from(e: AssetError) -> Self {
        Self {
            why: e.to_string(),
            network: e.is_transient(),
        }
    }
}

fn disk(e: &std::io::Error) -> Failed {
    Failed {
        why: e.to_string(),
        network: false,
    }
}

/// `Some(games)`: replaced; `None`: unchanged. The list in place is only replaced by one with games: the sign-in page
/// of a network is not one.
fn fetch_list(
    client: &HttpClient,
    repo_root: &str,
    dir: &Path,
    source: &ArcadeSource,
) -> Result<Option<u64>, Failed> {
    fs::create_dir_all(dir).map_err(|e| disk(&e))?;
    let dest = dir.join(format!("{}.xml", source.core));
    let fresh = dir.join(format!("{}.xml.new", source.core));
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
        Ok(DatDownload::NotModified) => Ok(None),
        Ok(DatDownload::Updated { etag, .. }) => match ArcadeList::load(&fresh) {
            Ok(list) => fs::rename(&fresh, &dest).map_err(|e| disk(&e)).map(|()| {
                // Written after the list: a lost ETag only costs one download.
                let written = match etag {
                    Some(etag) => fs::write(&etag_file, etag),
                    None => fs::remove_file(&etag_file),
                };
                if let Err(e) = written {
                    tracing::debug!("arcade list: ETag not saved: {e}");
                }
                Some(list.len() as u64)
            }),
            Err(e) => {
                tracing::warn!("arcade list of {}: {e}", source.core);
                Err(Failed {
                    // A cause, in English like the others of a download.
                    why: "the answer is not a list of games".to_owned(),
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
