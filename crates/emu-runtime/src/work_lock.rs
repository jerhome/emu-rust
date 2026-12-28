//! Lock of the working copies of one game (ADR 0027, design v8.1 §3.2): `<saves>/<core_id>/.<game>.disks.lock`, beside
//! the folders and covering all of `<game>.disks`, `<game> (n).disks`. Exclusive to create, complete or delete a folder,
//! shared while a core reads and writes the copies. The file is empty and never deleted: two processes would end up
//! locking two different files.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use crate::crash;
use crate::media::take_back;

/// Locks held, released on drop.
#[derive(Debug, Default)]
pub(crate) struct GameLocks {
    files: Vec<File>,
    played: Option<Box<Path>>,
}

impl Drop for GameLocks {
    fn drop(&mut self) {
        let Some(dir) = self.played.take() else {
            return;
        };
        if self.files.is_empty() || std::thread::panicking() {
            return;
        }
        // Without waiting: another window plays on the same copies, and does it when it stops.
        let alone = self
            .files
            .iter()
            .all(|f| f.unlock().is_ok() && try_lock(f, Mode::Exclusive).is_ok());
        if alone && let Err(e) = take_back(&dir) {
            tracing::warn!("save of the core not moved: {}", e.without_path());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Exclusive,
    Shared,
}

pub(crate) enum Attempt {
    Held(GameLocks),
    /// Another holder, of this process or not.
    Busy,
    /// The file cannot be created, opened or locked (rights, file system without locks).
    Impossible(io::Error),
}

impl GameLocks {
    /// A core is about to use the working copies of `dir`: once it is unloaded and the locks dropped, what it saved
    /// elsewhere comes back there ([`take_back`]).
    pub fn play(&mut self, dir: &Path) {
        self.played = Some(dir.into());
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// All the locks of `games` or none, without waiting. `games`: sanitized names; `saves_core_dir` must exist.
    pub fn try_acquire(saves_core_dir: &Path, games: &[String], mode: Mode) -> Attempt {
        let paths = games.iter().map(|game| lock_path(saves_core_dir, game));
        Self::try_acquire_files(paths, mode)
    }

    /// Same with the lock files themselves.
    pub fn try_acquire_files(files: impl IntoIterator<Item = PathBuf>, mode: Mode) -> Attempt {
        Self::try_acquire_resolved(files, mode, |path| fs::canonicalize(path))
    }

    fn try_acquire_resolved(
        files: impl IntoIterator<Item = PathBuf>,
        mode: Mode,
        resolve: impl Fn(&Path) -> io::Result<PathBuf>,
    ) -> Attempt {
        let mut held = Self::default();
        let mut paths: Vec<PathBuf> = Vec::new();
        for path in files {
            let file = match open(&path) {
                Ok(file) => file,
                Err(e) => return Attempt::Impossible(e),
            };
            // Two spellings of one file, where the file system ignores the case: it would refuse itself.
            let real = resolve(&path)
                .or_else(|_| std::path::absolute(&path))
                .unwrap_or_else(|_| path.clone());
            if paths.contains(&real) {
                continue;
            }
            match try_lock(&file, mode) {
                Ok(()) => held.files.push(file),
                Err(TryLockError::WouldBlock) => return Attempt::Busy,
                Err(TryLockError::Error(e)) => return Attempt::Impossible(e),
            }
            paths.push(real);
        }
        Attempt::Held(held)
    }

    /// From exclusive to shared. Released in between, conversions are not portable: another process may have taken a
    /// lock (`Busy`, nothing is held any more) or changed the folder before the shared lock (look at it again).
    pub fn share(self) -> Attempt {
        for file in &self.files {
            if let Err(e) = file.unlock() {
                return Attempt::Impossible(e);
            }
        }
        crash::between_locks();
        for file in &self.files {
            match try_lock(file, Mode::Shared) {
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => return Attempt::Busy,
                Err(TryLockError::Error(e)) => return Attempt::Impossible(e),
            }
        }
        Attempt::Held(self)
    }
}

fn try_lock(file: &File, mode: Mode) -> Result<(), TryLockError> {
    match mode {
        Mode::Exclusive => file.try_lock(),
        Mode::Shared => file.try_lock_shared(),
    }
}

pub(crate) fn lock_path(saves_core_dir: &Path, game: &str) -> PathBuf {
    saves_core_dir.join(format!(".{game}{LOCK_SUFFIX}"))
}

const LOCK_SUFFIX: &str = ".disks.lock";

fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Neither a link nor a pipe left there is followed or waited for.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// `.<game>.new-<pid>[-<n>]`: a folder being made. It never ends with `.disks`: nobody takes it for a finished one.
pub(crate) fn new_dir_name(game: &str, n: u32) -> String {
    let pid = std::process::id();
    if n == 0 {
        format!(".{game}.new-{pid}")
    } else {
        format!(".{game}.new-{pid}-{n}")
    }
}

/// `.<folder>.evicted-<pid>-<n>`: a folder being deleted.
pub(crate) fn evicted_dir_name(folder: &str, n: u32) -> String {
    format!(".{folder}.evicted-{}-{n}", std::process::id())
}

pub(crate) fn is_new_dir_of(name: &str, game: &str) -> bool {
    name.strip_prefix('.')
        .and_then(|n| n.strip_prefix(game))
        .and_then(|n| n.strip_prefix(".new-"))
        .is_some_and(is_numbers)
}

pub(crate) fn is_evicted_dir(name: &str) -> bool {
    name.starts_with('.')
        && name
            .rsplit_once(".disks.evicted-")
            .is_some_and(|(_, tail)| is_numbers(tail))
}

/// The game of a folder being made: the one whose lock says whether it still is.
pub(crate) fn game_of_new_dir(name: &str) -> Option<&str> {
    let (game, tail) = name.strip_prefix('.')?.rsplit_once(".new-")?;
    (!game.is_empty() && is_numbers(tail)).then_some(game)
}

/// The folder that was renamed to be deleted.
pub(crate) fn folder_of_evicted_dir(name: &str) -> Option<&str> {
    let (folder, tail) = name.strip_prefix('.')?.rsplit_once(".evicted-")?;
    (!folder.is_empty() && is_numbers(tail)).then_some(folder)
}

/// `.<folder>.reset`: written each time the player starts over (`work_note.rs`).
pub(crate) fn reset_mark_name(folder: &str) -> String {
    format!(".{folder}{RESET_SUFFIX}")
}

const RESET_SUFFIX: &str = ".reset";

/// The mark, or the temporary file it is written to.
fn is_reset_mark(name: &str) -> bool {
    let name = match name.rsplit_once(".tmp-") {
        Some((name, tail)) if is_numbers(tail) => name,
        _ => name,
    };
    name.strip_suffix(RESET_SUFFIX)
        .is_some_and(|folder| folder.ends_with(".disks"))
}

/// `<pid>` or `<pid>-<n>`.
fn is_numbers(text: &str) -> bool {
    let number = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    match text.split_once('-') {
        Some((pid, n)) => number(pid) && number(n),
        None => number(text),
    }
}

/// A name of this module in `<saves>/<core_id>/`: no game, no save. Whoever lists that folder skips it.
pub(crate) fn is_hidden_work_name(name: &str) -> bool {
    name.starts_with('.')
        && (name.ends_with(LOCK_SUFFIX)
            || is_evicted_dir(name)
            || is_reset_mark(name)
            || name
                .rsplit_once(".new-")
                .is_some_and(|(_, tail)| is_numbers(tail)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn held(attempt: Attempt) -> GameLocks {
        match attempt {
            Attempt::Held(locks) => locks,
            Attempt::Busy => panic!("busy"),
            Attempt::Impossible(e) => panic!("{e}"),
        }
    }

    #[test]
    fn a_lock_covers_one_game_and_is_released_on_drop() {
        let tmp = tempfile::tempdir().unwrap();
        let take = |list: &[&str], mode| GameLocks::try_acquire(tmp.path(), &names(list), mode);
        let playing = held(take(&["Foo"], Mode::Shared));
        let other = held(take(&["Foo"], Mode::Shared));
        assert!(matches!(take(&["Foo"], Mode::Exclusive), Attempt::Busy));
        // Another game, although `Foo (2).disks` may also be the second folder of `Foo`.
        held(take(&["Foo (2)"], Mode::Exclusive));
        // All or none.
        assert!(matches!(
            take(&["Foo (2)", "Foo"], Mode::Exclusive),
            Attempt::Busy
        ));
        held(take(&["Foo (2)"], Mode::Exclusive));
        drop((playing, other));
        let making = held(take(&["Foo"], Mode::Exclusive));
        assert!(matches!(take(&["Foo"], Mode::Shared), Attempt::Busy));
        let playing = held(making.share());
        held(take(&["Foo"], Mode::Shared));
        drop(playing);
        held(take(&["Foo", "Foo"], Mode::Exclusive));
        assert!(lock_path(tmp.path(), "Foo").is_file(), "never deleted");
    }

    /// Some network or virtual file systems do not resolve paths.
    #[test]
    fn a_path_that_cannot_be_resolved_is_locked_all_the_same() {
        let tmp = tempfile::tempdir().unwrap();
        let files = ["Foo", "Bar", "Foo"].map(|g| lock_path(tmp.path(), g));
        let take = || {
            GameLocks::try_acquire_resolved(files.clone(), Mode::Exclusive, |_| {
                Err(io::ErrorKind::Unsupported.into())
            })
        };
        let locks = held(take());
        assert_eq!(locks.files.len(), 2);
        assert!(matches!(take(), Attempt::Busy));
        drop(locks);
        held(take());
    }

    #[test]
    fn a_folder_or_a_link_in_place_of_the_lock_makes_it_impossible() {
        let tmp = tempfile::tempdir().unwrap();
        let take =
            |game: &str| GameLocks::try_acquire(tmp.path(), &names(&[game]), Mode::Exclusive);
        fs::create_dir(lock_path(tmp.path(), "Folder")).unwrap();
        assert!(matches!(take("Folder"), Attempt::Impossible(_)));
        #[cfg(unix)]
        {
            let target = tmp.path().join("target");
            std::os::unix::fs::symlink(&target, lock_path(tmp.path(), "Link")).unwrap();
            assert!(matches!(take("Link"), Attempt::Impossible(_)));
            assert!(!target.exists());
        }
    }

    #[test]
    fn hidden_names_are_told_from_those_of_games() {
        for game in ["Foo", "Foo (2)", ".hidden", "a.new-5"] {
            assert!(is_hidden_work_name(&format!(".{game}.disks.lock")));
            for n in [0, 3] {
                assert!(is_new_dir_of(&new_dir_name(game, n), game));
                assert!(is_hidden_work_name(&new_dir_name(game, n)));
            }
            let evicted = evicted_dir_name(&format!("{game}.disks"), 1);
            assert!(is_evicted_dir(&evicted) && is_hidden_work_name(&evicted));
            assert_eq!(
                folder_of_evicted_dir(&evicted),
                Some(&*format!("{game}.disks"))
            );
            let mark = reset_mark_name(&format!("{game}.disks"));
            assert!(is_hidden_work_name(&mark));
            assert!(is_hidden_work_name(&format!(".{mark}.tmp-12")));
            assert_eq!(game_of_new_dir(&new_dir_name(game, 0)), Some(game));
            assert_eq!(game_of_new_dir(&new_dir_name(game, 3)), Some(game));
        }
        assert_eq!(game_of_new_dir(".new-12"), None);
        for name in [".evicted-1-0", "a.evicted-1-0", ".a.evicted-x", ".a.new-1"] {
            assert_eq!(folder_of_evicted_dir(name), None, "{name}");
        }
        assert!(!is_new_dir_of(".Foo (2).new-12", "Foo"));
        assert!(!is_new_dir_of(".a.new-5.new-12", "a"));
        for name in [
            "Foo.disks",
            ".hidden.disks",
            ".hidden.srm",
            ".hidden.new-game",
            "Foo.disks.lock",
            "Foo.new-12",
            ".emu-rust-games",
            ".emu-rust-games.lock",
            "Foo.disks.reset",
            ".Foo.reset",
        ] {
            assert!(!is_hidden_work_name(name), "{name}");
        }
    }
}
