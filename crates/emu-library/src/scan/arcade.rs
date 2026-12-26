//! Archives of the arcade folder (design v8.5 §4): known by the name of the file, never by its content. They leave the
//! scan before any other rule sees them, so that the machine changes nothing for the other systems.

use std::rc::Rc;

use super::*;
use crate::ArcadeCheck;
use crate::arcade::check::{Content, check};
use crate::arcade::{ARCADE_SOURCES, ArcadeList, ArcadeSource};
use crate::archive::EntryAccess;
use crate::db::load_arcade_checks;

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

/// The archives of the arcade folder.
#[derive(Default)]
pub(super) struct Files {
    archives: Vec<Found>,
    /// Kept as games of another system: a core finds them beside the others all the same.
    others: Vec<PathBuf>,
}

/// Takes the archives of the arcade folder out of `found`. The other files of this folder are no games, unless the
/// library already has them. An archive recognised by its content in another system stays there.
pub(super) fn split(
    cat: &'static Catalog,
    existing: &HashMap<String, Existing>,
    found: &mut Vec<Found>,
) -> Files {
    let mut files = Files::default();
    if cat.arcade().is_none() {
        return files;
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
            files.others.push(f.path.clone());
            return true;
        }
        files.archives.push(std::mem::take(f));
        false
    });
    files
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

/// Archives by their name without extension, in lower case.
type Shelf = HashMap<String, Vec<PathBuf>>;

fn put_away(shelf: &mut Shelf, path: &Path) {
    let name = stem_of(path).to_ascii_lowercase();
    shelf.entry(name).or_default().push(path.to_path_buf());
}

/// The archives a core may open, each one read once per scan.
struct Archives<'a> {
    cancel: &'a AtomicBool,
    folders: HashMap<PathBuf, Shelf>,
    /// By [`ArcadeSource::system_folders`].
    system: HashMap<&'static str, Shelf>,
    read: HashMap<PathBuf, Rc<Content>>,
    /// Unreadable archives, to report.
    failures: Vec<(PathBuf, String)>,
}

impl<'a> Archives<'a> {
    fn new(files: &Files, lists: &Lists, options: &ScanOptions, cancel: &'a AtomicBool) -> Self {
        let mut folders: HashMap<PathBuf, Shelf> = HashMap::new();
        let archives = files.archives.iter().map(|f| f.path.as_path());
        for path in archives.chain(files.others.iter().map(PathBuf::as_path)) {
            if let Some(folder) = path.parent() {
                put_away(folders.entry(folder.to_path_buf()).or_default(), path);
            }
        }
        let mut system = HashMap::new();
        for folder in lists.iter().flat_map(|(source, _)| source.system_folders) {
            let Some(dir) = &options.system_dir else {
                break;
            };
            let mut shelf = Shelf::new();
            for entry in fs::read_dir(dir.join(folder))
                .into_iter()
                .flatten()
                .flatten()
            {
                let path = entry.path();
                if lower_ext(&path).is_some_and(|e| is_archive_ext(&e)) && path.is_file() {
                    put_away(&mut shelf, &path);
                }
            }
            system.insert(*folder, shelf);
        }
        Archives {
            cancel,
            folders,
            system,
            read: HashMap::new(),
            failures: Vec::new(),
        }
    }

    fn content(&mut self, path: &Path) -> Rc<Content> {
        if let Some(content) = self.read.get(path) {
            return Rc::clone(content);
        }
        let content = Rc::new(match read_header(path, self.cancel) {
            Ok(content) => content,
            Err(message) => {
                tracing::debug!("cannot scan {}: {message}", path.display());
                self.failures.push((path.to_path_buf(), message));
                Content::default()
            }
        });
        self.read.insert(path.to_path_buf(), Rc::clone(&content));
        content
    }

    /// The archives of a parent that a core finds: in the folder of the game, then in its own folders.
    fn of_parent(&mut self, source: &ArcadeSource, folder: &Path, name: &str) -> Vec<Rc<Content>> {
        let beside = self.folders.get(folder).and_then(|shelf| shelf.get(name));
        let mut paths = beside.cloned().unwrap_or_default();
        paths.extend(self.in_system(source, name));
        paths.retain(|path| opens(source, path));
        paths.iter().map(|path| self.content(path)).collect()
    }

    fn in_system(&self, source: &ArcadeSource, name: &str) -> Vec<PathBuf> {
        let shelves = source
            .system_folders
            .iter()
            .filter_map(|f| self.system.get(f));
        shelves
            .filter_map(|s| s.get(name))
            .flatten()
            .cloned()
            .collect()
    }

    fn check(
        &mut self,
        source: &ArcadeSource,
        list: &ArcadeList,
        path: &Path,
        name: &str,
    ) -> ArcadeCheck {
        let mut own = Vec::new();
        if opens(source, path) {
            own.push(self.content(path));
            for path in self.in_system(source, name) {
                own.push(self.content(&path));
            }
        }
        let folder = path.parent().unwrap_or(path);
        check(list, source, name, &own, &mut |parent| {
            self.of_parent(source, folder, parent)
        })
    }
}

fn opens(source: &ArcadeSource, path: &Path) -> bool {
    source.reads_7z || format_of(path) != Some(Format::SevenZ)
}

/// `Err`: the message to report. Nothing is decompressed.
fn read_header(path: &Path, cancel: &AtomicBool) -> Result<Content, String> {
    let format = format_of(path).ok_or_else(|| NO_GAME.to_owned())?;
    let archive =
        ArchiveReader::open(path, format, u64::MAX, cancel).map_err(|fault| fault.message())?;
    let mut content = Content {
        files: HashSet::new(),
        readable: true,
        whole: true,
    };
    for file in archive.entries.iter().map(|e| &e.info) {
        if !file.is_file || file.size == 0 {
            continue;
        }
        match file.crc32 {
            Some(crc32) if file.access == EntryAccess::Readable => {
                content.files.insert((crc32, file.size));
            }
            _ => content.whole = false,
        }
    }
    Ok(content)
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
    /// Path of each game and what the lists say of it.
    games: Vec<(String, Vec<ArcadeCheck>)>,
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
    /// Titles and checks are worked out again for every archive: a list or a BIOS may have come. A row is written only
    /// if it changes.
    pub(super) fn run(
        mut self,
        conn: &mut Connection,
        files: &Files,
        progress: &mut dyn FnMut(&ScanProgress),
    ) -> Result<Outcome, LibraryError> {
        let mut out = Outcome::default();
        if files.archives.is_empty() {
            return Ok(out);
        }
        let lists = load_lists(self.options.arcade_lists.as_deref(), self.report);
        let mut archives = Archives::new(files, &lists, self.options, self.cancel);
        let mut pending = Vec::new();
        let mut last_emit: Option<Instant> = None;
        for found in &files.archives {
            if is_cancelled(self.cancel) {
                out.cancelled = true;
                break;
            }
            self.state.files_seen += 1;
            self.state.current = Some(found.path.clone());
            let examined = self.examine(found, &lists, &mut archives);
            // Stopped in the middle of an archive: what was read of it says nothing.
            if is_cancelled(self.cancel) {
                out.cancelled = true;
                break;
            }
            self.report.errors.append(&mut archives.failures);
            if let Some((row, checks)) = examined {
                match (row, self.existing.get(&found.key)) {
                    (Some(row), Some(old)) if row.is_stored(old) => self.report.unchanged += 1,
                    (Some(row), _) => pending.push(row),
                    (None, _) => {}
                }
                out.games.push((found.key.clone(), checks));
            }
            if pending.len() >= BATCH {
                self.store(conn, &mut pending, &mut out)?;
            }
            if last_emit.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL) {
                last_emit = Some(Instant::now());
                progress(self.state);
            }
        }
        self.store(conn, &mut pending, &mut out)?;
        Ok(out)
    }

    /// `None`: no game (BIOS, nothing inside). Without a row, the archive cannot be read: a game already listed stays as
    /// it is, no longer checked.
    fn examine<'f>(
        &mut self,
        found: &'f Found,
        lists: &Lists,
        archives: &mut Archives<'_>,
    ) -> Option<(Option<Row<'f>>, Vec<ArcadeCheck>)> {
        let stem = stem_of(&found.path);
        let name = stem.to_ascii_lowercase();
        let is_game = |list: &ArcadeList| list.title(&name).is_some() && !list.is_bios(&name);
        if lists.iter().any(|(_, list)| list.is_bios(&name))
            && !lists.iter().any(|(_, l)| is_game(l))
        {
            self.seen.remove(&found.key);
            return None;
        }
        let known = self.existing.get(&found.key).is_some_and(|old| {
            old.system == ARCADE_ID
                && old.file_size == to_i64(found.file_size)
                && old.mtime == found.mtime
        });
        let mut readable = true;
        if !known || !lists.is_empty() {
            let content = archives.content(&found.path);
            readable = content.readable;
            if content.whole && content.files.is_empty() {
                self.report.ignored_empty += 1;
                self.seen.remove(&found.key);
                return None;
            }
        }
        let checks: Vec<ArcadeCheck> = lists
            .iter()
            .map(|(source, list)| archives.check(source, list, &found.path, &name))
            .collect();
        let (title, how) = match checks.iter().find_map(|c| c.title.clone()) {
            Some(title) => (title, Identification::Name),
            None => (stem, Identification::Unknown),
        };
        Some((readable.then_some(Row { found, title, how }), checks))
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

/// Keeps what each list says of each game. Run once the rows of moved files are merged: their ids are final.
pub(super) fn store_checks(tx: &Connection, outcome: &Outcome) -> Result<(), LibraryError> {
    if outcome.games.is_empty() {
        return Ok(());
    }
    let mut stored = load_arcade_checks(tx)?;
    let mut id_of = tx
        .prepare("SELECT id FROM game WHERE path = ?1")
        .map_err(db_error)?;
    let mut delete = tx
        .prepare("DELETE FROM arcade_check WHERE game = ?1")
        .map_err(db_error)?;
    let mut insert = tx
        .prepare(
            "INSERT INTO arcade_check (game, core, title, status, missing, poor, samples)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .map_err(db_error)?;
    for (path, checks) in &outcome.games {
        let id: Option<i64> = id_of
            .query_row([path], |r| r.get(0))
            .optional()
            .map_err(db_error)?;
        // An unreadable archive that was not listed.
        let Some(id) = id else { continue };
        if stored.remove(&id).unwrap_or_default() == *checks {
            continue;
        }
        delete.execute([id]).map_err(db_error)?;
        for c in checks {
            let missing = c.missing.join("\n");
            insert
                .execute(params![
                    id,
                    c.core,
                    c.title,
                    c.status.key(),
                    missing,
                    c.poor,
                    c.samples
                ])
                .map_err(db_error)?;
        }
    }
    Ok(())
}
