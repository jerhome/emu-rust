//! Helpers shared by the integration tests (not a test crate by itself). Every tree is generated in a temporary folder; Python 3 is only needed for the big generated tree (`tests/tools/mktidy.py`).
#![allow(dead_code)]

#[path = "../../../../tests/support/test_dir.rs"]
mod test_dir;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use emu_library::{
    Game, GameId, Library, ScanOptions, ScanReport, TidyOptions, TidyPlan, TidyReport, TidyStatus,
    TidyUnit,
};
pub use test_dir::TestDir;

pub fn never() -> AtomicBool {
    AtomicBool::new(false)
}

pub fn write(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

pub fn set_mtime(path: &Path, secs: u64) {
    let f = fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

/// Stored (uncompressed) zip.
pub fn zip_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

pub fn zip_of(path: &Path, files: &[(&str, &[u8])]) {
    write(path, &zip_bytes(files));
}

/// Deterministic incompressible-ish bytes (no header: the extension alone decides the system).
pub fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 24) as u8
        })
        .collect()
}

/// A temporary `roms/` folder and its library, on disk (for [`Base::sql`]) or in memory.
pub struct Base {
    pub dir: TestDir,
    pub roms: PathBuf,
    pub lib: Library,
}

impl Base {
    pub fn in_memory() -> Self {
        let dir = TestDir::new();
        let roms = dir.path().join("roms");
        fs::create_dir(&roms).unwrap();
        let lib = Library::open_in_memory().unwrap();
        Base { dir, roms, lib }
    }

    pub fn on_disk() -> Self {
        let mut base = Self::in_memory();
        base.lib = Library::open(&base.dir.path().join("library.sqlite"))
            .unwrap()
            .0;
        base
    }

    /// A second connection to the library on disk.
    pub fn sqlite(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("library.sqlite")).unwrap()
    }

    pub fn sql(&self, sql: &str) {
        self.sqlite().execute_batch(sql).unwrap();
    }

    pub fn scan(&mut self) -> ScanReport {
        scan(&mut self.lib, &self.roms)
    }

    pub fn find(&self, name: &str) -> Option<Game> {
        let games = self.lib.games().unwrap();
        games
            .into_iter()
            .find(|g| g.path.file_name().unwrap() == name)
    }

    pub fn game(&self, name: &str) -> Game {
        self.find(name)
            .unwrap_or_else(|| panic!("{name} not in library"))
    }
}

/// A temporary `roms/` root with a sibling journal folder.
pub struct Fx {
    pub tmp: TestDir,
    pub roms: PathBuf,
    pub journals: PathBuf,
}

impl Fx {
    pub fn new() -> Self {
        // Generate the shared python tree (the only fork) before this test can take any lock.
        let _ = template();
        let tmp = TestDir::new();
        let roms = tmp.path().join("roms");
        fs::create_dir(&roms).unwrap();
        let journals = tmp.uncanonical_path().join("rangement");
        Fx {
            tmp,
            roms,
            journals,
        }
    }

    pub fn options(&self) -> TidyOptions {
        TidyOptions::new(&self.roms, &self.journals).unwrap()
    }

    pub fn plan(&self, library: &Library) -> TidyPlan {
        library
            .plan_tidy(&self.options(), &never(), &mut |_| {})
            .unwrap()
    }

    pub fn scan(&self, library: &mut Library) {
        scan(library, &self.roms);
    }

    pub fn journal_files(&self) -> Vec<PathBuf> {
        let Ok(rd) = fs::read_dir(&self.journals) else {
            return Vec::new();
        };
        let mut v: Vec<PathBuf> = rd
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("journal-") && n.ends_with(".txt"))
            })
            .collect();
        v.sort();
        v
    }
}

pub fn scan(library: &mut Library, root: &Path) -> ScanReport {
    let options = ScanOptions {
        roots: vec![root.to_path_buf()],
        ..Default::default()
    };
    library.scan(&options, &never(), &mut |_| {}).unwrap()
}

/// Ids of the units the UI checks by default (`Sure`), moves included.
pub fn sure_ids(plan: &TidyPlan) -> Vec<u32> {
    plan.units
        .iter()
        .filter(|u| matches!(u.status, TidyStatus::Sure(_)) && u.system.is_some())
        .map(|u| u.id)
        .collect()
}

pub fn apply(library: &mut Library, fx: &Fx, plan: &TidyPlan, ids: &[u32]) -> TidyReport {
    library
        .apply_tidy(&fx.options(), plan, ids, &never(), &mut |_| {})
        .unwrap()
}

pub fn undo(library: &mut Library, fx: &Fx, journal: &Path) -> TidyReport {
    library
        .undo_tidy(&fx.options(), journal, &never(), &mut |_| {})
        .unwrap()
}

/// The unit whose first source (or whole folder) is `primary` (relative, `/`) or whose title is `primary`.
pub fn unit<'p>(plan: &'p TidyPlan, primary: &str) -> &'p TidyUnit {
    plan.units
        .iter()
        .find(|u| {
            u.whole_dir
                .as_ref()
                .is_some_and(|w| w.from == Path::new(primary))
                || u.moves.iter().any(|m| m.from == Path::new(primary))
                || u.title == primary
        })
        .unwrap_or_else(|| panic!("no unit for {primary}: {:#?}", plan.units))
}

/// Every file under `root`: relative path (`/`) to content; folders as `path/` with empty content. Links are not
/// followed. Hard links show as distinct entries (the test then sees a leftover second name).
pub fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if meta.is_dir() {
                out.insert(format!("{rel}/"), Vec::new());
                walk(&path, root, out);
            } else if meta.is_symlink() {
                out.insert(
                    rel,
                    format!("->{}", fs::read_link(&path).unwrap().display()).into_bytes(),
                );
            } else {
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// Files only (folders dropped): what must never be lost.
pub fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    tree(root)
        .into_iter()
        .filter(|(k, _)| !k.ends_with('/'))
        .collect()
}

/// Contents of every file, sorted, ignoring where they are: "nothing lost, nothing duplicated".
pub fn contents(root: &Path) -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = files(root).into_values().collect();
    v.sort();
    v
}

/// What the database says, without the paths' spelling: `(id, path relative to root, favorite, plays, media)`.
pub type Row = (GameId, String, bool, u32, Vec<String>);

pub fn rows(library: &Library, root: &Path) -> Vec<Row> {
    let rel = |p: &Path| {
        p.strip_prefix(root)
            .unwrap_or_else(|_| panic!("{p:?} not under {root:?}"))
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    };
    let mut v: Vec<Row> = library
        .games()
        .unwrap()
        .iter()
        .map(|g: &Game| {
            (
                g.id,
                rel(&g.path),
                g.favorite,
                g.play_count,
                g.media.iter().map(|m| rel(m)).collect(),
            )
        })
        .collect();
    v.sort();
    v
}

/// Every game of the library points at an existing path (file or folder).
pub fn assert_rows_exist(library: &Library) {
    for g in library.games().unwrap() {
        assert!(
            fs::symlink_metadata(&g.path).is_ok(),
            "row {:?} points at a missing path {:?}",
            g.title,
            g.path
        );
        for m in &g.media {
            assert!(
                fs::symlink_metadata(m).is_ok(),
                "media {m:?} of {:?} is missing",
                g.title
            );
        }
    }
}

pub fn python3_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        Command::new("python3")
            .args(["-I", "-c", "pass"])
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

/// The pristine tree of `mktidy.py`, generated ONCE per test binary (the only subprocess of these tests: a child
/// forked while another test thread holds an OS lock inherits it until its `exec`, a spurious `TidyBusy`).
/// `Fx::new` forces it too, so it is done before any test of the binary takes a lock. Every test gets a copy.
fn template() -> Option<&'static Path> {
    static TEMPLATE: OnceLock<Option<PathBuf>> = OnceLock::new();
    TEMPLATE
        .get_or_init(|| {
            if !python3_available() {
                return None;
            }
            let exe = std::env::current_exe().unwrap();
            let name = exe.file_stem().unwrap().to_string_lossy().into_owned();
            // One folder per process (the same binary may run twice at once); leftovers of old runs are swept.
            let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
            fs::create_dir_all(base).unwrap();
            let old = std::time::Duration::from_secs(3600);
            for e in fs::read_dir(base).unwrap().flatten() {
                let stale = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > old));
                if stale && e.file_name().to_string_lossy().starts_with("mktidy-") {
                    let _ = fs::remove_dir_all(e.path());
                }
            }
            let root = base.join(format!("mktidy-{name}-{}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            let out = root.join("gen");
            let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/tools/mktidy.py");
            let status = Command::new("python3")
                .arg("-I")
                .arg(script)
                .arg(&out)
                .status()
                .expect("python3 runs");
            assert!(status.success(), "mktidy.py failed");
            Some(out)
        })
        .as_deref()
}

/// Recursive copy keeping symlinks (as they are), file contents and modification times.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let kind = e.file_type().unwrap();
        if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(fs::read_link(&src).unwrap(), &dst).unwrap();
        } else if kind.is_dir() {
            copy_tree(&src, &dst);
        } else {
            fs::copy(&src, &dst).unwrap();
            let mtime = fs::metadata(&src).unwrap().modified().unwrap();
            fs::File::options()
                .write(true)
                .open(&dst)
                .unwrap()
                .set_modified(mtime)
                .unwrap();
        }
    }
    // Windows refuses `set_modified` on a folder opened for reading (PermissionDenied): unix only.
    #[cfg(unix)]
    {
        let mtime = fs::metadata(from).unwrap().modified().unwrap();
        fs::File::open(to).unwrap().set_modified(mtime).unwrap();
    }
}

/// A private copy of the generated tree in a new temporary folder (`<tmp>/gen`); `None` without python3.
pub fn generated_copy() -> Option<(TestDir, PathBuf)> {
    let Some(template) = template() else {
        eprintln!("python3 not found: generated-tree test skipped");
        return None;
    };
    let tmp = TestDir::new();
    let out = tmp.path().join("gen");
    copy_tree(template, &out);
    Some((tmp, out))
}

/// The big generated tree of `tests/tools/mktidy.py`; `None` (with a message) when python3 is missing.
pub struct Generated {
    pub _tmp: TestDir,
    pub out: PathBuf,
    pub roms: PathBuf,
    pub journals: PathBuf,
}

pub fn generate() -> Option<Generated> {
    let (tmp, out) = generated_copy()?;
    Some(Generated {
        roms: out.join("roms"),
        journals: tmp.uncanonical_path().join("rangement"),
        out,
        _tmp: tmp,
    })
}

impl Generated {
    pub fn options(&self) -> TidyOptions {
        TidyOptions::new(&self.roms, &self.journals).unwrap()
    }
}

/// Unix: true when this process may write inside a folder whose write bit was removed (root, some CI sandboxes).
#[cfg(unix)]
pub fn ignores_permissions(scratch: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch.join("perm-probe");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    let writable = fs::write(dir.join("x"), b"x").is_ok();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    writable
}
