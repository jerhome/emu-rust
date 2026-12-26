//! Archives of the arcade folder (design v8.5 §4): known by the name of the file, never by its content. They leave the
//! scan before any other rule sees them, so that the machine changes nothing for the other systems.

use super::*;
use crate::arcade::{ARCADE_SOURCES, ArcadeList, ArcadeSource, ArcadeStatus};

/// Whether the folders of a file give it to the arcade machine: the first folder below the root named after a system
/// decides, then the root itself. Under a root named after another system, never.
fn in_folder(cat: &Catalog, folders: &[String]) -> bool {
    let Some((root, below)) = folders.split_first() else {
        return false;
    };
    let is_system = |name: &String| cat.system(name).is_some();
    if root != ARCADE_ID && is_system(root) {
        return false;
    }
    below.iter().find(|name| is_system(name)).unwrap_or(root) == ARCADE_ID
}

/// Takes the archives of the arcade folder out of `found`. The other files of this folder are no games, unless the
/// library already has them. An archive recognised by its content in another system stays there.
pub(super) fn split(
    cat: &'static Catalog,
    existing: &HashMap<String, Existing>,
    found: &mut Vec<Found>,
) -> Vec<Found> {
    let mut archives = Vec::new();
    if cat.arcade().is_none() {
        return archives;
    }
    let disks: HashSet<&String> = existing.values().flat_map(|old| &old.media).collect();
    found.retain_mut(|f| {
        if !in_folder(cat, &f.folders) {
            return true;
        }
        let old = existing.get(&f.key);
        if f.is_dir || !lower_ext(&f.path).is_some_and(|e| is_archive_ext(&e)) {
            return old.is_some() || disks.contains(&f.key);
        }
        if old.is_some_and(|old| is_frozen(cat, &f.key, old) || known_by_content(old, f)) {
            return true;
        }
        archives.push(std::mem::take(f));
        false
    });
    archives
}

/// A date alone changes when a library is copied: only another size tells another content.
fn known_by_content(old: &Existing, found: &Found) -> bool {
    old.system != ARCADE_ID
        && matches!(
            old.identification.as_str(),
            "sha1" | "crc32_size" | "serial"
        )
        && old.file_size == to_i64(found.file_size)
}

type Lists = Vec<(&'static ArcadeSource, ArcadeList)>;

/// A missing list is not an error; a list that cannot be used is one, and the scan goes on without it.
fn load_lists(dir: Option<&Path>, report: &mut ScanReport) -> Lists {
    let mut lists = Vec::new();
    for source in ARCADE_SOURCES {
        let Some(path) = dir.map(|d| d.join(format!("{}.xml", source.core))) else {
            break;
        };
        match ArcadeList::load(&path) {
            Ok(list) => lists.push((source, list)),
            Err(LibraryError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                let message = match e {
                    LibraryError::ArcadeList { message, .. } => message,
                    other => hash_error_message(&other),
                };
                tracing::warn!("cannot use the arcade list {}: {message}", path.display());
                report.errors.push((path, message));
            }
        }
    }
    lists
}

/// `(core, title)` for each list that knows an archive as a game, in the order of [`ARCADE_SOURCES`].
type Titles = Vec<(&'static str, String)>;

/// What the lists say of an archive, by its name; `None`: it is a BIOS, not a game.
fn titles_of(lists: &Lists, stem: &str) -> Option<Titles> {
    let name = stem.to_ascii_lowercase();
    let titles: Titles = lists
        .iter()
        .filter(|(_, list)| !list.is_bios(&name))
        .filter_map(|(source, list)| Some((source.core, list.title(&name)?.to_owned())))
        .collect();
    let bios = titles.is_empty() && lists.iter().any(|(_, list)| list.is_bios(&name));
    (!bios).then_some(titles)
}

/// Whether the archive holds anything, told from its header; `Err`: the message to report.
fn has_content(found: &Found, cancel: &AtomicBool) -> Result<bool, String> {
    let format = format_of(&found.path).ok_or_else(|| NO_GAME.to_owned())?;
    let archive = ArchiveReader::open(&found.path, format, u64::MAX, cancel)
        .map_err(|fault| fault.message())?;
    let mut files = archive.entries.iter().map(|e| &e.info);
    Ok(files.any(|e| e.is_file && e.size > 0))
}

struct Row<'f> {
    found: &'f Found,
    title: String,
    how: Identification,
}

impl Row<'_> {
    fn is_stored(&self, old: &Existing) -> bool {
        old.system == ARCADE_ID
            && old.file_size == to_i64(self.found.file_size)
            && old.mtime == self.found.mtime
            && old.title == self.title
            && old.identification == identification_text(self.how)
            && old.pinned
    }

    /// The row of the path keeps its id, so its favourite and its history. A cover belongs to the old system.
    fn store(&self, tx: &Connection, old: Option<&Existing>) -> Result<(), LibraryError> {
        if let Some(old) = old.filter(|old| old.system != ARCADE_ID) {
            for table in ["cover WHERE game", "game_media WHERE game_id"] {
                tx.execute(&format!("DELETE FROM {table} = ?1"), [old.id])
                    .map_err(db_error)?;
            }
        }
        tx.execute(
            "INSERT INTO game (path, system, size, file_size, mtime_unix, title, identification, pinned, scan_pending)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, 1, 1)
             ON CONFLICT(path) DO UPDATE SET entry = NULL, system = excluded.system, size = excluded.size,
                 file_size = excluded.file_size, mtime_unix = excluded.mtime_unix, crc32 = NULL, sha1 = NULL,
                 crc32_nh = NULL, sha1_nh = NULL, title = excluded.title, identification = excluded.identification,
                 pinned = 1, is_dir = 0, region = NULL, needs_32x = NULL, scan_pending = 1",
            params![
                self.found.key,
                ARCADE_ID,
                to_i64(self.found.file_size),
                self.found.mtime,
                self.title,
                identification_text(self.how),
            ],
        )
        .map_err(db_error)?;
        Ok(())
    }
}

/// What the end of the scan needs of this pass.
#[derive(Default)]
pub(super) struct Outcome {
    /// Paths of the new rows.
    pub(super) inserted: Vec<String>,
    /// Path of each game and its titles.
    games: Vec<(String, Titles)>,
    pub(super) cancelled: bool,
}

pub(super) struct Pass<'a> {
    pub(super) options: &'a ScanOptions,
    pub(super) cancel: &'a AtomicBool,
    pub(super) existing: &'a HashMap<String, Existing>,
    pub(super) seen: &'a mut HashSet<String>,
    pub(super) state: &'a mut ScanProgress,
    pub(super) report: &'a mut ScanReport,
}

impl Pass<'_> {
    /// Titles are worked out again for every archive; a row is written only if it changes.
    pub(super) fn run(
        mut self,
        conn: &mut Connection,
        archives: &[Found],
        progress: &mut dyn FnMut(&ScanProgress),
    ) -> Result<Outcome, LibraryError> {
        let mut out = Outcome::default();
        if archives.is_empty() {
            return Ok(out);
        }
        let lists = load_lists(self.options.arcade_lists.as_deref(), self.report);
        let mut pending = Vec::new();
        let mut last_emit = Instant::now();
        for found in archives {
            if is_cancelled(self.cancel) {
                out.cancelled = true;
                break;
            }
            self.state.files_seen += 1;
            self.state.current = Some(found.path.clone());
            if let Some((row, titles)) = self.examine(found, &lists) {
                match self.existing.get(&found.key) {
                    Some(old) if row.is_stored(old) => self.report.unchanged += 1,
                    _ => pending.push(row),
                }
                out.games.push((found.key.clone(), titles));
            }
            if pending.len() >= BATCH {
                self.store(conn, &mut pending, &mut out)?;
            }
            if last_emit.elapsed() >= PROGRESS_INTERVAL {
                last_emit = Instant::now();
                progress(self.state);
            }
        }
        self.store(conn, &mut pending, &mut out)?;
        Ok(out)
    }

    /// `None`: no game (BIOS, nothing inside), or an archive that cannot be read, whose row stays as it is.
    fn examine<'f>(&mut self, found: &'f Found, lists: &Lists) -> Option<(Row<'f>, Titles)> {
        let stem = stem_of(&found.path);
        let Some(titles) = titles_of(lists, &stem) else {
            self.seen.remove(&found.key);
            return None;
        };
        let read = self.existing.get(&found.key).is_some_and(|old| {
            old.system == ARCADE_ID
                && old.file_size == to_i64(found.file_size)
                && old.mtime == found.mtime
        });
        if !read {
            match has_content(found, self.cancel) {
                Ok(true) => {}
                Ok(false) => {
                    self.report.ignored_empty += 1;
                    self.seen.remove(&found.key);
                    return None;
                }
                // The loop stops at the next file.
                Err(_) if is_cancelled(self.cancel) => return None,
                Err(message) => {
                    tracing::debug!("cannot scan {}: {message}", found.path.display());
                    self.report.errors.push((found.path.clone(), message));
                    return None;
                }
            }
        }
        let (title, how) = match titles.first() {
            Some((_, title)) => (title.clone(), Identification::Name),
            None => (stem, Identification::Unknown),
        };
        Some((Row { found, title, how }, titles))
    }

    /// Writes `pending` in one short transaction, then empties it.
    fn store(
        &mut self,
        conn: &mut Connection,
        pending: &mut Vec<Row<'_>>,
        out: &mut Outcome,
    ) -> Result<(), LibraryError> {
        if pending.is_empty() {
            return Ok(());
        }
        let tx = conn.transaction().map_err(db_error)?;
        for row in pending.iter() {
            row.store(&tx, self.existing.get(&row.found.key))?;
        }
        tx.commit().map_err(db_error)?;
        for row in pending.drain(..) {
            if row.how != Identification::Unknown {
                self.state.identified += 1;
            }
            if self.existing.contains_key(&row.found.key) {
                self.report.updated += 1;
            } else {
                self.report.added += 1;
                out.inserted.push(row.found.key.clone());
            }
        }
        Ok(())
    }
}

/// Keeps the title each list gives to each game. Run once the rows of moved files are merged: their ids are final.
pub(super) fn store_titles(tx: &Connection, outcome: &Outcome) -> Result<(), LibraryError> {
    if outcome.games.is_empty() {
        return Ok(());
    }
    let mut stored: HashMap<i64, Vec<(String, Option<String>)>> = HashMap::new();
    let mut select = tx
        .prepare("SELECT game, core, title FROM arcade_check")
        .map_err(db_error)?;
    let rows = select
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
        .map_err(db_error)?;
    for row in rows {
        let (game, title) = row.map_err(db_error)?;
        stored.entry(game).or_default().push(title);
    }
    let mut id_of = tx
        .prepare("SELECT id FROM game WHERE path = ?1")
        .map_err(db_error)?;
    let mut delete = tx
        .prepare("DELETE FROM arcade_check WHERE game = ?1")
        .map_err(db_error)?;
    let mut insert = tx
        .prepare(
            "INSERT INTO arcade_check (game, core, title, status, missing, poor) VALUES (?1, ?2, ?3, ?4, '', 0)",
        )
        .map_err(db_error)?;
    for (path, titles) in &outcome.games {
        let id: Option<i64> = id_of
            .query_row([path], |r| r.get(0))
            .optional()
            .map_err(db_error)?;
        let Some(id) = id else { continue };
        let old = stored.remove(&id).unwrap_or_default();
        let same = old.len() == titles.len()
            && titles.iter().all(|(core, title)| {
                old.iter()
                    .any(|(c, t)| c == core && t.as_deref() == Some(title))
            });
        if same {
            continue;
        }
        delete.execute([id]).map_err(db_error)?;
        for (core, title) in titles {
            insert
                .execute(params![id, core, title, ArcadeStatus::Unchecked.key()])
                .map_err(db_error)?;
        }
    }
    Ok(())
}
