//! Game identity (2.1, `docs/design/v2.1-identite-disques.md` §2.1): the `save_name` that keys SRAM, states,
//! per-game options and the `.disks` folder, attributed once per core by the registry
//! `<saves>/<core_id>/.emu-rust-games`. Homonyms get `<base> (n)`; nothing existing is ever renamed.
//!
//! Writes (all under `saves_core_dir`): the registry (atomic, under the inter-process lock
//! `.emu-rust-games.lock`), the lock file itself, a `.corrupt-<unix>` copy of an unusable registry, and the
//! inherited `<save_name>.srm` of a homonym (atomic, only when absent). Nothing is ever renamed, moved or deleted.

use std::collections::hash_map::{self, HashMap};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::content::io_error;
use crate::error::{RuntimeError, file_name};
use crate::media::{ContentSpec, NO_GAME_NAME, is_playlist, parse_playlist, possible_games};
use crate::saves::{
    FileMode, STATE_SLOTS, game_name_from_path, game_name_from_str, read_bounded, write_atomic,
    write_atomic_with,
};
use crate::snapshot::{SnapshotLimits, folder_fingerprint};
use crate::work_lock::{Attempt, GameLocks, Mode, is_hidden_work_name};
use crate::workcopy::{
    self, DirState, ManifestEntry, Origin, escape, path_from_key, path_key, source_key, unescape,
};

/// Who this game is for saves: resolved before loading (the UI needs it for per-game options), then handed to
/// [`crate::Emulator::load_content_as`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameIdentity {
    /// `<base>` or `<base> (n)`: `.srm`, states, per-game options, `<save_name>.disks`.
    pub save_name: String,
    /// 1 = bare name (`save_name == base_name()`).
    pub index: u32,
    /// `GET_SAVE_DIRECTORY`: `<saves>/<core_id>/` for index 1, `<saves>/<core_id>/<save_name>/` otherwise,
    /// whatever the index under [`SaveScope::Game`] or for a CD of an archive that has another name than its saves.
    pub core_save_dir: PathBuf,
    /// Set only by the launch that attributed the name (or found the registry unusable).
    pub notice: Option<IdentityNotice>,
    /// 1.0 / 2.0 name (`game_name_from_path`, `MediaSet::name`, `no-game`).
    base: String,
    /// Fingerprint of the primary source; `None` for `NoGame` and the 2.0 fallback.
    fingerprint: Option<Fingerprint>,
    /// Attributed by this launch to a homonym whose entry 1 is `legacy`.
    inherits_legacy: bool,
    /// Several registry entries share this game's base name (`StateOrigin::Ambiguous`).
    homonyms: bool,
}

/// Size + CRC32 of the whole file (≤ 64 MiB) or of its first and last MiB. Written as `game_fp=<size>:<crc32>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fingerprint {
    size: u64,
    crc32: u32,
}

/// One-shot banner for the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityNotice {
    /// Homonym separated from the game that keeps the bare name (`first`). `sram_copied`: `<base>.srm` was copied
    /// to `<save_name>.srm`; `legacy_states`: states of the shared 2.0 name exist and stay with `first`.
    Homonym {
        first: PathBuf,
        sram_copied: bool,
        legacy_states: bool,
    },
    /// Registry unreadable or too large: 2.0 behaviour (bare name) for this session, registry left untouched.
    RegistryUnusable,
}

/// Where a core's own files go (`cores.toml` `save_scope`, design v5.0 §3.2, §10 n° 1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SaveScope {
    /// `GET_SAVE_DIRECTORY` = `<saves>/<core_id>/`, or `<saves>/<core_id>/<save_name>/` for a homonym (2.1).
    #[default]
    Core,
    /// `GET_SAVE_DIRECTORY` = `<saves>/<core_id>/<save_name>/` for every game of the core, index 1 included
    /// (cap32 names its differential `<image>.sav` after the image only). SRAM, states, `.disks` and the registry
    /// stay flat under `<saves>/<core_id>/`.
    Game,
}

/// Input of [`resolve_game_identity`]. `primary = None` for `NoGame` (fixed identity, outside the registry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityRequest<'a> {
    /// `<saves>/<core_id>/`: registry, `.srm`, `.disks`.
    pub saves_core_dir: &'a Path,
    /// `<states>/<core_id>/`: checked so that `<base> (n)` never captures a foreign state file.
    pub states_core_dir: &'a Path,
    /// Owned: derived from a file stem for `ContentSpec::File`.
    pub base_name: String,
    /// User `.m3u`, else first image, else the file (the archive for a zip); a CD's `.cue` / `.chd` / `.iso`; the
    /// folder of a game folder (fingerprinted by its file list, design v4.0 §10 n° 4).
    pub primary: Option<&'a Path>,
    /// [`SaveScope::Game`]: `core_save_dir` is the per-game sub-folder for every game. [`identity_request_for`] gives
    /// [`SaveScope::Core`]; the caller then applies the scope of the core with [`Self::widen_scope`].
    pub scope: SaveScope,
    /// Name, without extension, of the file taken out of an archive that the core gets: some cores name files after
    /// it. Two archives that each hold a `disc.cue` would share them, so they get the per-game sub-folder, unless it is
    /// the `save_name`, which no other game has. Compared once that one is known: an archive renamed since keeps it.
    inner_name: Option<&'a OsStr>,
}

impl GameIdentity {
    /// 2.0 behaviour: bare name, index 1, `core_save_dir = saves_core_dir`, no fingerprint, no notice. Used for
    /// `NoGame`, as the registry fallback, and by [`crate::Emulator::load_content`] when resolution fails.
    pub fn legacy(base_name: &str, saves_core_dir: &Path) -> Self {
        Self {
            save_name: base_name.to_owned(),
            index: 1,
            core_save_dir: saves_core_dir.to_path_buf(),
            notice: None,
            base: base_name.to_owned(),
            fingerprint: None,
            inherits_legacy: false,
            homonyms: false,
        }
    }

    /// The 1.0 / 2.0 game name this identity was resolved from.
    pub fn base_name(&self) -> &str {
        &self.base
    }

    /// `true` if this launch attributed `save_name` to a homonym whose entry 1 is `legacy`: the UI then copies
    /// `<base>.toml` to `<save_name>.toml` (`inherit_game_options`).
    pub fn inherits_legacy(&self) -> bool {
        self.inherits_legacy
    }

    /// Value of the `game_fp=` state header line; `None` when no fingerprint is known.
    pub(crate) fn game_fp(&self) -> Option<String> {
        self.fingerprint
            .map(|fp| format!("{}:{:08x}", fp.size, fp.crc32))
    }

    /// Several games of the registry share the base name: a state without `game_fp` may be another one's.
    pub(crate) fn has_homonyms(&self) -> bool {
        self.homonyms
    }
}

impl IdentityRequest<'_> {
    /// 2.0 identity (bare name, no fingerprint) honouring [`Self::scope`]: what [`resolve_game_identity`] gives
    /// for `NoGame` or an unusable registry, and what a caller should use when resolution fails.
    pub fn fallback_identity(&self) -> GameIdentity {
        let base = game_name_from_str(&self.base_name);
        let mut identity = GameIdentity::legacy(&base, self.saves_core_dir);
        identity.core_save_dir = self.core_save_dir(&base, 1);
        identity
    }

    /// `GET_SAVE_DIRECTORY` of a game: the per-game sub-folder for a homonym, for every game under
    /// [`SaveScope::Game`] (`no-game/` without content), and for a file of another name than its saves.
    fn core_save_dir(&self, save_name: &str, index: u32) -> PathBuf {
        let shared = index <= 1
            && self.scope == SaveScope::Core
            && self.inner_name.is_none_or(|inner| inner == save_name);
        if shared {
            self.saves_core_dir.to_path_buf()
        } else {
            self.saves_core_dir.join(save_name)
        }
    }

    /// Applies the scope of the core without narrowing the one already asked for.
    pub fn widen_scope(&mut self, scope: SaveScope) {
        if scope == SaveScope::Game {
            self.scope = scope;
        }
    }
}

/// Request for `spec` (base name and primary source, §2.1). Filters `Media { set, .. }` only (C1).
pub fn identity_request_for<'a>(
    spec: &'a ContentSpec,
    saves_core_dir: &'a Path,
    states_core_dir: &'a Path,
) -> IdentityRequest<'a> {
    let (base_name, primary) = match spec {
        ContentSpec::File(rom) => (game_name_from_path(rom), Some(rom.as_path())),
        ContentSpec::Media { set, .. } => (
            game_name_from_str(&set.name),
            set.playlist
                .as_deref()
                .or(set.images.first().map(PathBuf::as_path)),
        ),
        ContentSpec::NoGame => (NO_GAME_NAME.to_owned(), None),
        // 4.0 game folder (design v4.0 §10 n° 4): named after the folder itself (`name` may already be a
        // `save_name` such as `G (2)`), identified by it: two folders of the same name are two games. `start`
        // plays no part (`--rom dir/START.EXE` is the same game as `dir`).
        ContentSpec::Folder { dir, name, .. } => (
            dir.file_name().map_or_else(
                || game_name_from_str(name),
                |n| game_name_from_str(&n.to_string_lossy()),
            ),
            Some(dir.as_path()),
        ),
        // The `.7z`, never the copy.
        ContentSpec::ZipCopy { archive } | ContentSpec::ArchivedDisc { archive, .. } => {
            (game_name_from_path(archive), Some(archive.as_path()))
        }
    };
    let inner_name = match spec {
        ContentSpec::ArchivedDisc { disc, .. } => disc.content().file_stem(),
        _ => None,
    };
    IdentityRequest {
        saves_core_dir,
        states_core_dir,
        base_name,
        primary,
        scope: SaveScope::Core,
        inner_name,
    }
}

/// Registry file in `<saves>/<core_id>/`.
pub(crate) const REGISTRY_NAME: &str = ".emu-rust-games";
const LOCK_NAME: &str = ".emu-rust-games.lock";
const HEADER: &[u8] = b"emu-rust games 1";
/// A larger registry was not written by us: never parsed, never rewritten.
const MAX_REGISTRY_BYTES: usize = 8 * 1024 * 1024;
/// Files up to this size are fingerprinted whole; larger ones by their first and last [`FP_EDGE`] bytes.
const FP_WHOLE_MAX: u64 = 64 * 1024 * 1024;
const FP_EDGE: u64 = 1024 * 1024;
/// `<base> (n)`: most suffixes tried before giving up (the caller then falls back to the 2.0 name).
const MAX_SUFFIX: u32 = 9999;
/// Same bound as the working-copy folders of `media.rs` (`<base> (n).disks`, rule 3).
const MAX_WORK_DIRS: u32 = 64;

/// Resolves (or attributes) the identity of a game in the registry of `req.saves_core_dir`. Idempotent. Writes
/// only the registry, its lock and inherited `.srm` copies (atomic, missing target only). An unusable registry
/// is not an error: 2.0 identity with [`IdentityNotice::RegistryUnusable`].
pub fn resolve_game_identity(req: &IdentityRequest<'_>) -> Result<GameIdentity, RuntimeError> {
    // Already sanitized by `identity_request_for`; done again for hand-built requests (it is idempotent).
    let base = game_name_from_str(&req.base_name);
    let saves = req.saves_core_dir;
    let Some(primary) = req.primary else {
        return Ok(req.fallback_identity());
    };
    let mut source = Primary::open(primary)?;
    fs::create_dir_all(saves).map_err(|e| io_error(saves, e))?;
    let _lock = RegistryLock::acquire(saves)?;
    let registry_path = saves.join(REGISTRY_NAME);
    let mut entries = match read_registry(&registry_path)? {
        Registry::Entries(entries) => entries,
        Registry::Unusable(reason) => {
            tracing::warn!(
                "{}: {reason}; game identity falls back to the 2.0 name for this session",
                registry_path.display()
            );
            keep_corrupt_copy(&registry_path);
            let mut identity = req.fallback_identity();
            identity.notice = Some(IdentityNotice::RegistryUnusable);
            return Ok(identity);
        }
    };
    let before = entries.clone();
    let mut notice = None;
    let mut inherits_legacy = false;

    let chosen = if let Some(i) = rule_same_path(&entries, &source) {
        // Rule 1: same path, even if the content changed (a replaced ROM keeps its saves, as in 1.0).
        let e = &mut entries[i];
        if e.size != source.size || e.mtime.is_none() || e.mtime != source.mtime {
            let fp = source.fingerprint()?;
            e.size = fp.size;
            e.crc = fp.crc32;
        }
        e.mtime = source.mtime;
        e.path.clone_from(&source.raw_key);
        i
    } else if let Some(i) = rule_moved(&entries, &mut source, &base)? {
        // Rule 2: the recorded file is gone and this one has its content: moved or renamed.
        let e = &mut entries[i];
        tracing::info!(save_name = %e.save_name, "game moved or renamed: saves follow");
        e.mtime = source.mtime;
        e.path.clone_from(&source.raw_key);
        i
    } else {
        let existing = Radicals::list(saves, req.states_core_dir)?;
        let (save_name, index) = match rule_disks_folder(&entries, &source, saves, &base, true)? {
            // Rule 3: a 2.0 working-copy folder recorded copies of this source.
            DisksFolder::Found(name, n) => (name, n),
            // Rule 4: bare name if free in the registry (adopting 1.0 / 2.0 files), else the first free suffix.
            // Never undecided here: the content was read.
            DisksFolder::None | DisksFolder::Undecided { .. } => {
                attribute(&entries, &existing, saves, &base)?
            }
        };
        let fp = source.fingerprint()?;
        let legacy = index == 1 && existing.contains_stem(&base);
        entries.push(Entry {
            save_name: save_name.clone(),
            base: base.clone(),
            index,
            legacy,
            size: fp.size,
            mtime: source.mtime,
            crc: fp.crc32,
            path: source.raw_key.clone(),
        });
        if index >= 2 {
            let legacy_base = bare_name_was_shared(&entries, &existing, &base);
            let first = entries.iter().find(|e| same_name(&e.save_name, &base));
            // Not registered yet: the owner of `<base>.disks` (2.0), else unknown (empty path).
            let first = first
                .map(|e| path_from_key(&e.path))
                .or_else(|| disks_owner(saves, &base))
                .unwrap_or_default();
            inherits_legacy = legacy_base;
            let sram_copied = legacy_base && inherit_sram(saves, &base, &save_name);
            let legacy_states = legacy_base && has_states(req.states_core_dir, &base);
            notice = Some(IdentityNotice::Homonym {
                first,
                sram_copied,
                legacy_states,
            });
            tracing::info!(%save_name, sram_copied, "homonym separated from `{base}`");
        }
        entries.len() - 1
    };

    if entries != before {
        write_registry(&registry_path, &entries)?;
    }
    let e = &entries[chosen];
    let homonyms = entries
        .iter()
        .filter(|o| same_name(&o.base, &e.base))
        .count()
        > 1;
    Ok(GameIdentity {
        save_name: e.save_name.clone(),
        index: e.index,
        core_save_dir: req.core_save_dir(&e.save_name, e.index),
        notice,
        base,
        fingerprint: Some(Fingerprint {
            size: e.size,
            crc32: e.crc,
        }),
        inherits_legacy,
        homonyms,
    })
}

/// What [`preview_save_name`] can tell of the name a launch would give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveNamePreview {
    /// The launch uses this name: already attributed to the game, or the free bare name, whose 1.0 / 2.0 files the
    /// game adopts.
    Name(String),
    /// The bare name belongs to another game: the launch will attribute `save_name`, so the game has no options of
    /// its own yet.
    Homonym {
        save_name: String,
        /// Bare name whose options the launch copies to `save_name` when that one has none
        /// ([`GameIdentity::inherits_legacy`]).
        inherits_from: Option<String>,
    },
    /// Only the content could tell (it is never read here): the game may be a recorded one that was moved or renamed,
    /// or the source of a 2.0 working-copy folder. The options of another game must not be taken for its own.
    Undecided {
        /// Name the launch gives if the content matches, when the game also has the recorded base name.
        likely: Option<String>,
    },
}

/// The `save_name` that [`resolve_game_identity`] would give now, without writing, locking or creating anything, and
/// without reading the game itself (a user `.m3u` excepted): cheap enough for the UI thread, whatever the size.
///
/// Same rules, in the same order. Never fails: when the launch would fall back to the 2.0 name (registry unreadable
/// or of an unknown version, game file missing, I/O error), so does this, with [`SaveNamePreview::Name`]. A missing
/// registry or core folder is an empty registry. Only a forecast: another launch may take the name in between.
pub fn preview_save_name(req: &IdentityRequest<'_>) -> SaveNamePreview {
    try_preview(req).unwrap_or_else(|e| {
        tracing::debug!("save name not previewed ({e}): 2.0 name");
        SaveNamePreview::Name(game_name_from_str(&req.base_name))
    })
}

fn try_preview(req: &IdentityRequest<'_>) -> Result<SaveNamePreview, RuntimeError> {
    let base = game_name_from_str(&req.base_name);
    let Some(primary) = req.primary else {
        return Ok(SaveNamePreview::Name(base));
    };
    let source = Primary::stat(primary)?;
    let Registry::Entries(entries) = read_registry(&req.saves_core_dir.join(REGISTRY_NAME))? else {
        return Ok(SaveNamePreview::Name(base));
    };
    if let Some(i) = rule_same_path(&entries, &source) {
        return Ok(SaveNamePreview::Name(entries[i].save_name.clone()));
    }
    // Rule 2 needs the content (or the file list of a folder, which is never recorded with a time).
    let mut moved = entries
        .iter()
        .filter(|e| {
            if source.is_dir {
                e.mtime.is_none()
            } else {
                e.size == source.size
            }
        })
        .filter(|e| source_gone(e))
        .peekable();
    if moved.peek().is_some() {
        return Ok(SaveNamePreview::Undecided {
            likely: only(moved.filter(|e| same_name(&e.base, &base))).map(|e| e.save_name.clone()),
        });
    }
    let existing = Radicals::list(req.saves_core_dir, req.states_core_dir)?;
    let saves = req.saves_core_dir;
    let (save_name, index) = match rule_disks_folder(&entries, &source, saves, &base, false)? {
        DisksFolder::Found(name, n) => (name, n),
        DisksFolder::Undecided { likely } => return Ok(SaveNamePreview::Undecided { likely }),
        DisksFolder::None => attribute(&entries, &existing, saves, &base)?,
    };
    if index <= 1 {
        return Ok(SaveNamePreview::Name(save_name));
    }
    Ok(SaveNamePreview::Homonym {
        save_name,
        inherits_from: bare_name_was_shared(&entries, &existing, &base).then_some(base),
    })
}

/// One registry line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    save_name: String,
    /// 1.0 / 2.0 name the entry was created for (kept when the file is later renamed: rule 2).
    base: String,
    index: u32,
    /// Files of the bare name existed before this entry: they may have been shared by homonyms in 2.0.
    legacy: bool,
    size: u64,
    mtime: Option<u128>,
    /// Fingerprint CRC32 (whole file or first + last MiB, see [`fingerprint_of`]).
    crc: u32,
    /// `workcopy::path_key` of the canonical primary source.
    path: Vec<u8>,
}

/// Names are compared case-insensitively: on Windows and macOS `G (2).srm` and `g (2).srm` are one file.
fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn suffixed(base: &str, n: u32) -> String {
    if n <= 1 {
        base.to_owned()
    } else {
        format!("{base} ({n})")
    }
}

/// The user's primary source, `stat`ed once; read only when a fingerprint is needed. A game folder is
/// fingerprinted at once by its file list ([`folder_fingerprint`]: listing and `stat` only, no file read).
struct Primary {
    path: PathBuf,
    /// A game folder: rule 3 (2.0 working copies) never applies, `size` is the total of its files.
    is_dir: bool,
    /// `path_key` of the canonical path (what the registry stores).
    raw_key: Vec<u8>,
    /// [`registry_key`] of `raw_key` (what is compared).
    key: Vec<u8>,
    size: u64,
    mtime: Option<u128>,
    fingerprint: Option<Fingerprint>,
}

impl Primary {
    fn open(path: &Path) -> Result<Self, RuntimeError> {
        let mut source = Self::stat(path)?;
        if source.is_dir {
            let (size, crc32) = folder_fingerprint(path, &SnapshotLimits::DEFAULT)?;
            source.size = size;
            source.fingerprint = Some(Fingerprint { size, crc32 });
        }
        Ok(source)
    }

    /// [`Self::open`] without listing a game folder: its `size` is 0 and its fingerprint unknown.
    fn stat(path: &Path) -> Result<Self, RuntimeError> {
        let meta = fs::metadata(path).map_err(|e| io_error(path, e))?;
        let canonical = canonical(path);
        let raw_key = path_key(&canonical);
        if meta.is_dir() {
            // A folder's own mtime misses changes deeper down: no mtime, the list is the fingerprint.
            return Ok(Self {
                path: path.to_path_buf(),
                is_dir: true,
                key: registry_key(&raw_key),
                raw_key,
                size: 0,
                mtime: None,
                fingerprint: None,
            });
        }
        if !meta.is_file() {
            return Err(RuntimeError::InvalidMediaSet(format!(
                "{} is not a file",
                file_name(path)
            )));
        }
        Ok(Self {
            path: path.to_path_buf(),
            is_dir: false,
            key: registry_key(&raw_key),
            raw_key,
            size: meta.len(),
            mtime: mtime_ns(&meta),
            fingerprint: None,
        })
    }

    fn fingerprint(&mut self) -> Result<Fingerprint, RuntimeError> {
        if let Some(fp) = self.fingerprint {
            return Ok(fp);
        }
        let file = File::open(&self.path).map_err(|e| io_error(&self.path, e))?;
        let size = file.metadata().map_err(|e| io_error(&self.path, e))?.len();
        let fp = fingerprint_of(file, size).map_err(|e| io_error(&self.path, e))?;
        // The file may have changed since `open`: what was hashed is what is recorded.
        self.size = fp.size;
        self.fingerprint = Some(fp);
        Ok(fp)
    }
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

fn mtime_ns(meta: &fs::Metadata) -> Option<u128> {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
}

/// Whole file up to [`FP_WHOLE_MAX`], else first and last [`FP_EDGE`] bytes: never more than 2 MiB read for an
/// image CD or a hard-disk file.
fn fingerprint_of(mut input: impl Read + Seek, size: u64) -> io::Result<Fingerprint> {
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut feed = |input: &mut dyn Read, limit: u64| -> io::Result<()> {
        let mut limited = input.take(limit);
        loop {
            match limited.read(&mut buf) {
                Ok(0) => return Ok(()),
                Ok(n) => hasher.update(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    };
    if size <= FP_WHOLE_MAX {
        feed(&mut input, size)?;
    } else {
        feed(&mut input, FP_EDGE)?;
        input.seek(SeekFrom::Start(size - FP_EDGE))?;
        feed(&mut input, FP_EDGE)?;
    }
    Ok(Fingerprint {
        size,
        crc32: hasher.finalize(),
    })
}

/// Path key compared by the registry: the manifest's key, with on Windows the case folded and the `\\?\`
/// prefix of `canonicalize` removed (the manifest format itself is unchanged).
fn registry_key(raw: &[u8]) -> Vec<u8> {
    #[cfg(windows)]
    {
        fold_windows_key(&String::from_utf8_lossy(raw)).into_bytes()
    }
    #[cfg(not(windows))]
    {
        raw.to_vec()
    }
}

#[cfg(any(windows, test))]
fn fold_windows_key(path: &str) -> String {
    let path = match path.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
    };
    path.to_lowercase()
}

fn rule_same_path(entries: &[Entry], source: &Primary) -> Option<usize> {
    entries
        .iter()
        .position(|e| registry_key(&e.path) == source.key)
}

/// The recorded file of `e` no longer exists.
fn source_gone(e: &Entry) -> bool {
    matches!(fs::symlink_metadata(path_from_key(&e.path)), Err(err) if err.kind() == io::ErrorKind::NotFound)
}

/// The item of an iterator that has exactly one.
fn only<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    items.next().filter(|_| items.next().is_none())
}

/// Rule 2. The fingerprint is computed only if an entry could match (same size, recorded path gone).
fn rule_moved(
    entries: &[Entry],
    source: &mut Primary,
    base: &str,
) -> Result<Option<usize>, RuntimeError> {
    if !entries
        .iter()
        .any(|e| e.size == source.size && source_gone(e))
    {
        return Ok(None);
    }
    let fp = source.fingerprint()?;
    let candidates: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.size == fp.size && e.crc == fp.crc32 && source_gone(e))
        .map(|(i, _)| i)
        .collect();
    // Two moved copies of one file: the one of the same name first.
    Ok(candidates
        .iter()
        .copied()
        .find(|&i| same_name(&entries[i].base, base))
        .or(candidates.first().copied()))
}

/// Outcome of [`rule_disks_folder`].
enum DisksFolder {
    None,
    /// Name and index of the folder.
    Found(String, u32),
    /// Only without reading the files: a recorded copy has the size of one of them. `likely`: folder that records
    /// the path of this source, else the only one whose recorded source is gone (moved since).
    Undecided {
        likely: Option<String>,
    },
}

/// Rule 3: `<base>.disks` / `<base> (n).disks` whose manifest holds a `Set` copy of this source (path, or
/// size + CRC32 of the whole file) and whose name is not in the registry yet.
/// Without `read_files`, paths and sizes only.
fn rule_disks_folder(
    entries: &[Entry],
    source: &Primary,
    saves: &Path,
    base: &str,
    read_files: bool,
) -> Result<DisksFolder, RuntimeError> {
    // No 2.0 working-copy folder was ever made for a game folder (4.0).
    if source.is_dir {
        return Ok(DisksFolder::None);
    }
    // A user playlist is not copied: its entries are, so they are what the manifest recorded (path, or size +
    // CRC32 of the whole file for an entry of at most `FP_WHOLE_MAX`: a moved folder).
    let mut files: Vec<SetFile> = if is_playlist(&source.path) {
        parse_playlist(&source.path)
            .unwrap_or_default()
            .iter()
            .filter_map(|p| SetFile::open(p))
            .collect()
    } else {
        // The manifest records the CRC32 of whole files: comparable to a whole-file fingerprint only.
        let crc = if source.size <= FP_WHOLE_MAX {
            Crc::Pending
        } else {
            Crc::TooLarge
        };
        vec![SetFile {
            path: source.path.clone(),
            key: source.key.clone(),
            size: source.size,
            crc,
        }]
    };
    fn any_name(name: &str) -> bool {
        !name.is_empty() && !name.contains(['/', '\\'])
    }
    // Folders of a copy of the same size, not compared; those whose recorded source is gone.
    let mut undecided = false;
    let mut moved = Vec::new();
    for n in 1..=MAX_WORK_DIRS {
        let name = suffixed(base, n);
        if entries.iter().any(|e| same_name(&e.save_name, &name)) {
            continue;
        }
        let dir = saves.join(format!("{name}.disks"));
        let DirState::Manifest(recorded) = workcopy::inspect(&dir, any_name)? else {
            continue;
        };
        let mut found = false;
        let mut same_size = false;
        let mut gone = false;
        'set: for e in recorded.entries.iter().filter(|e| e.origin == Origin::Set) {
            for file in &mut files {
                if registry_key(e.source_key()) == file.key {
                    found = true;
                    break 'set;
                }
                if e.source_key().is_empty() || e.source_size_crc().0 != file.size {
                    continue;
                }
                if !read_files {
                    if !matches!(file.crc, Crc::TooLarge) {
                        same_size = true;
                        gone |= e.source_path().is_some_and(|p| !p.exists());
                    }
                } else if file.crc() == Some(e.source_size_crc().1) {
                    found = true;
                    break 'set;
                }
            }
        }
        if found {
            return Ok(if undecided {
                DisksFolder::Undecided { likely: Some(name) }
            } else {
                DisksFolder::Found(name, n)
            });
        }
        undecided |= same_size;
        if gone {
            moved.push(name);
        }
    }
    Ok(if undecided {
        DisksFolder::Undecided {
            likely: only(moved.into_iter()),
        }
    } else {
        DisksFolder::None
    })
}

/// One file of the game as copied into a working-copy folder (the primary source, or an entry of its `.m3u`).
struct SetFile {
    path: PathBuf,
    key: Vec<u8>,
    size: u64,
    crc: Crc,
}

/// Whole-file CRC32, computed at most once and only when a recorded copy has the same size.
enum Crc {
    Pending,
    Known(u32),
    /// Over `FP_WHOLE_MAX`: compared by path only here (`choose_work_dir` still finds its folder by content).
    TooLarge,
}

impl SetFile {
    fn open(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
        let size = meta.len();
        Some(Self {
            path: path.to_path_buf(),
            key: registry_key(&path_key(&canonical(path))),
            size,
            crc: if size <= FP_WHOLE_MAX {
                Crc::Pending
            } else {
                Crc::TooLarge
            },
        })
    }

    /// `None` when too large or unreadable (an unreadable file is simply « no match », logged once).
    fn crc(&mut self) -> Option<u32> {
        if let Crc::Pending = self.crc {
            let read = File::open(&self.path).and_then(|f| fingerprint_of(f, self.size));
            match read {
                Ok(fp) => self.crc = Crc::Known(fp.crc32),
                Err(e) => {
                    tracing::warn!("cannot read {}: {e}", self.path.display());
                    self.crc = Crc::TooLarge;
                }
            }
        }
        match self.crc {
            Crc::Known(crc) => Some(crc),
            _ => None,
        }
    }
}

/// Rule 4.
///
/// Called only when rule 3 found no folder of this source: a `<base>.disks` whose manifest holds present `Set`
/// copies of a source that still exists therefore belongs to another game (the 2.0 owner of the bare name, not launched in 2.1 yet), which must
/// keep `<base>` when it comes (design §2.2). Suffixed candidates already skip any existing `<base> (n).*`, which
/// covers the `<save_name> (n).disks` folders made by `choose_work_dir` for a replaced image.
fn attribute(
    entries: &[Entry],
    existing: &Radicals,
    saves: &Path,
    base: &str,
) -> Result<(String, u32), RuntimeError> {
    let in_registry = |name: &str| entries.iter().any(|e| same_name(&e.save_name, name));
    if !in_registry(base) && disks_owner(saves, base).is_none() {
        return Ok((base.to_owned(), 1));
    }
    (2..=MAX_SUFFIX)
        .map(|n| (suffixed(base, n), n))
        .find(|(name, _)| !in_registry(name) && !existing.contains_stem(name))
        .ok_or_else(|| {
            RuntimeError::InvalidMediaSet(format!("no free save name left for `{base}`"))
        })
}

/// Whether the files of the bare name may have been shared by homonyms in 2.0: a new one then inherits them.
fn bare_name_was_shared(entries: &[Entry], existing: &Radicals, base: &str) -> bool {
    entries
        .iter()
        .find(|e| same_name(&e.save_name, base))
        // Without an entry 1, the bare-name files predate the registry.
        .map_or_else(|| existing.contains_stem(base), |e| e.legacy)
}

/// Source of the first present `Set` copy recorded in `<name>.disks` (readable manifest only), if that source
/// still exists: the folder then belongs to the game made from it. A source that is gone (folder moved or renamed
/// before the first 2.1 launch) reserves nothing: the game gets `<name>` as in 2.0 and `choose_work_dir` finds its
/// copies by content.
fn disks_owner(saves: &Path, name: &str) -> Option<PathBuf> {
    fn any_name(name: &str) -> bool {
        !name.is_empty() && !name.contains(['/', '\\'])
    }
    let dir = saves.join(format!("{name}.disks"));
    let DirState::Manifest(recorded) = workcopy::inspect(&dir, any_name).ok()? else {
        return None;
    };
    recorded
        .entries
        .iter()
        .filter(|e| e.origin == Origin::Set)
        .filter(|e| workcopy::is_regular_file(&dir.join(&e.copy)).unwrap_or(false))
        .filter_map(|e| e.source_path())
        .find(|source| source.is_file())
}

/// Lower-cased names of `<saves>/<core_id>/` and `<states>/<core_id>/`, listed once.
struct Radicals(Vec<String>);

impl Radicals {
    fn list(saves: &Path, states: &Path) -> Result<Self, RuntimeError> {
        let mut names = Vec::new();
        for dir in [saves, states] {
            let read = match fs::read_dir(dir) {
                Ok(read) => read,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(io_error(dir, e)),
            };
            for entry in read {
                let entry = entry.map_err(|e| io_error(dir, e))?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !is_hidden_work_name(&name) {
                    names.push(name.to_lowercase());
                }
            }
        }
        Ok(Self(names))
    }

    /// A file or folder named `name` or `name.<ext>` (`G (2).srm`, `G (2).state0`, `G (2).disks`, `G (2)/`).
    fn contains_stem(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.0
            .iter()
            .any(|n| *n == name || n.rsplit_once('.').is_some_and(|(stem, _)| stem == name))
    }
}

/// Copies `<base>.srm` to `<save_name>.srm` if the target is absent; `true` if a copy was made.
fn inherit_sram(saves: &Path, base: &str, save_name: &str) -> bool {
    let from = saves.join(format!("{base}.srm"));
    let to = saves.join(format!("{save_name}.srm"));
    match fs::symlink_metadata(&from) {
        Ok(meta) if meta.is_file() => {}
        _ => return false,
    }
    match fs::symlink_metadata(&to) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        _ => return false,
    }
    let copied = File::open(&from).and_then(|mut input| {
        write_atomic_with(&to, FileMode::Default, |out| {
            io::copy(&mut input, out).map(drop)
        })
    });
    match copied {
        Ok(()) => {
            tracing::info!("{} copied to {}", from.display(), to.display());
            true
        }
        Err(e) => {
            tracing::warn!("cannot copy {} to {}: {e}", from.display(), to.display());
            false
        }
    }
}

fn has_states(states: &Path, base: &str) -> bool {
    (0..STATE_SLOTS).any(|slot| states.join(format!("{base}.state{slot}")).is_file())
}

/// Exclusive lock on `.emu-rust-games.lock`, released on drop. A file system without locks (some network
/// mounts) works unprotected rather than not at all, as for `cores/.lock`: two launches at the same instant may
/// then both attribute a name (the last registry write wins; nothing is deleted). The working copies have
/// locks of their own (`work_lock.rs`).
struct RegistryLock {
    _file: Option<File>,
}

impl RegistryLock {
    fn acquire(saves: &Path) -> Result<Self, RuntimeError> {
        let path = saves.join(LOCK_NAME);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| io_error(&path, e))?;
        match file.lock() {
            Ok(()) => Ok(Self { _file: Some(file) }),
            Err(e) => {
                tracing::warn!(
                    "{}: lock not available ({e}); concurrent launches are not protected",
                    path.display()
                );
                Ok(Self { _file: None })
            }
        }
    }
}

enum Registry {
    Entries(Vec<Entry>),
    Unusable(&'static str),
}

fn read_registry(path: &Path) -> Result<Registry, RuntimeError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Ok(Registry::Unusable("not a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Registry::Entries(Vec::new())),
        Err(e) => return Err(io_error(path, e)),
    }
    let bytes = read_bounded(path, MAX_REGISTRY_BYTES).map_err(|e| io_error(path, e))?;
    if bytes.len() > MAX_REGISTRY_BYTES {
        return Ok(Registry::Unusable("larger than 8 MiB"));
    }
    Ok(decode(&bytes).map_or(
        Registry::Unusable("not a valid registry"),
        Registry::Entries,
    ))
}

/// Whether the game of this save name would get it again without its working copies: only a folder tells the name of a
/// game the registry has lost (rule 3). `false` when the registry cannot be used.
pub(crate) fn is_registered(saves_core_dir: &Path, save_name: &str) -> bool {
    matches!(
        read_registry(&saves_core_dir.join(REGISTRY_NAME)),
        Ok(Registry::Entries(entries)) if entries.iter().any(|e| same_name(&e.save_name, save_name))
    )
}

/// The one of `games` (names that `<game>.disks` or `<game> (n).disks` may stand for) whose working copies `copies` are;
/// `None`: not sure.
pub(crate) fn game_of_folder(
    saves_core_dir: &Path,
    games: &[String],
    copies: &[ManifestEntry],
) -> Option<String> {
    if let [only] = games {
        return Some(only.clone());
    }
    let Ok(Registry::Entries(entries)) = read_registry(&saves_core_dir.join(REGISTRY_NAME)) else {
        return None;
    };
    let known: Vec<(&String, &Entry)> = games
        .iter()
        .filter_map(|g| Some((g, entries.iter().find(|e| same_name(&e.save_name, g))?)))
        .collect();
    if let [(only, _)] = known[..] {
        return Some(only.clone());
    }
    let made_from = |entry: &Entry| {
        let path = path_from_key(&entry.path);
        let mut keys = vec![registry_key(&entry.path)];
        if is_playlist(&path) {
            let listed = parse_playlist(&path).unwrap_or_default();
            keys.extend(listed.iter().map(|p| registry_key(&source_key(p))));
        }
        copies
            .iter()
            .any(|c| c.origin == Origin::Set && keys.contains(&registry_key(c.source_key())))
    };
    let mut owners = known.iter().filter(|(_, entry)| made_from(entry));
    match (owners.next(), owners.next()) {
        (Some((game, _)), None) => Some((*game).clone()),
        _ => None,
    }
}

/// `.emu-rust-games.corrupt-<unix>` next to the registry (never a link, never twice for the same size).
fn keep_corrupt_copy(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if !meta.is_file() {
        return;
    }
    // The original stays in place anyway: an oversized file is not duplicated.
    if meta.len() > MAX_REGISTRY_BYTES as u64 {
        tracing::warn!(
            "{} is larger than 8 MiB: left in place, not copied",
            path.display()
        );
        return;
    }
    let Some(dir) = path.parent() else { return };
    let prefix = format!("{REGISTRY_NAME}.corrupt-");
    let already = fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        e.file_name().to_string_lossy().starts_with(&prefix)
            && e.metadata().is_ok_and(|m| m.len() == meta.len())
    });
    if already {
        return;
    }
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let copy = dir.join(format!("{prefix}{unix}"));
    let copied = File::open(path).and_then(|mut input| {
        write_atomic_with(&copy, FileMode::Default, |out| {
            io::copy(&mut input, out).map(drop)
        })
    });
    match copied {
        Ok(()) => tracing::warn!("unusable registry kept as {}", copy.display()),
        Err(e) => tracing::warn!("cannot keep a copy of {}: {e}", path.display()),
    }
}

fn write_registry(path: &Path, entries: &[Entry]) -> Result<(), RuntimeError> {
    write_atomic(path, &encode(entries), FileMode::Default).map_err(|e| io_error(path, e))
}

// Format: a header line, then one line per game, tab-separated:
// save_name, base, index, legacy (0/1), size, mtime in ns (`-` if unknown), fingerprint crc32 (8 hex), source
// path key. Text fields are escaped like the manifest's (`%XX` for `%`, control bytes and DEL).

fn encode(entries: &[Entry]) -> Vec<u8> {
    let mut out = HEADER.to_vec();
    out.push(b'\n');
    for e in entries {
        escape(e.save_name.as_bytes(), &mut out);
        out.push(b'\t');
        escape(e.base.as_bytes(), &mut out);
        let mtime = e.mtime.map_or_else(|| "-".to_owned(), |m| m.to_string());
        out.extend_from_slice(
            format!(
                "\t{}\t{}\t{}\t{mtime}\t{:08x}\t",
                e.index,
                u8::from(e.legacy),
                e.size,
                e.crc
            )
            .as_bytes(),
        );
        escape(&e.path, &mut out);
        out.push(b'\n');
    }
    out
}

fn decode(bytes: &[u8]) -> Option<Vec<Entry>> {
    let body = bytes.strip_suffix(b"\n")?;
    let mut lines = body.split(|&b| b == b'\n');
    if lines.next()? != HEADER {
        return None;
    }
    let mut out: Vec<Entry> = Vec::new();
    for line in lines {
        let fields: Vec<&[u8]> = line.split(|&b| b == b'\t').collect();
        let [save_name, base, index, legacy, size, mtime, crc, path] = fields.as_slice() else {
            return None;
        };
        let text = |f: &[u8]| std::str::from_utf8(f).ok().map(str::to_owned);
        let save_name = String::from_utf8(unescape(save_name)?).ok()?;
        let base = String::from_utf8(unescape(base)?).ok()?;
        let index: u32 = text(index)?.parse().ok()?;
        // Names become file names: only what this module could have produced is accepted.
        if index == 0
            || base.is_empty()
            || game_name_from_str(&base) != base
            || save_name != suffixed(&base, index)
            || out.iter().any(|e| same_name(&e.save_name, &save_name))
        {
            return None;
        }
        let legacy = match *legacy {
            b"0" => false,
            b"1" => true,
            _ => return None,
        };
        let mtime = match *mtime {
            b"-" => None,
            m => Some(text(m)?.parse().ok()?),
        };
        if crc.len() != 8 {
            return None;
        }
        let path = unescape(path)?;
        if path.is_empty() {
            return None;
        }
        out.push(Entry {
            save_name,
            base,
            index,
            legacy,
            size: text(size)?.parse().ok()?,
            mtime,
            crc: u32::from_str_radix(&text(crc)?, 16).ok()?,
            path,
        });
    }
    Some(out)
}

/// Outcome of [`relocate_identities`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelocateReport {
    /// `.emu-rust-games` registries rewritten.
    pub registries: u32,
    /// Registry entries whose source path changed.
    pub entries: u32,
    /// `.disks` manifests (`.emu-rust-disks`) rewritten.
    pub manifests: u32,
    /// Unreadable registries or manifests, and moves refused because the target path is already used by another
    /// identity (entry left as is), with a reason in English.
    pub skipped: Vec<(PathBuf, String)>,
}

/// Rewrites the source paths `from -> to` in every `<saves_dir>/<core_id>/.emu-rust-games` and in the `.disks`
/// manifests (under their lock, atomic) after a ROM tidying (ADR 0023 §4.5 step 5). Paths are compared through
/// `registry_key` of their canonical form; a path under a moved folder follows it. `from` no longer exists when
/// this runs: the caller passes paths built from an already canonical root. Unreadable registry: left as is
/// (reported in `skipped`). Never renames, moves or deletes a save file. Idempotent.
pub fn relocate_identities(
    saves_dir: &Path,
    moves: &[(PathBuf, PathBuf)],
) -> Result<RelocateReport, RuntimeError> {
    let mut report = RelocateReport::default();
    let table: Vec<Relocation> = moves
        .iter()
        .map(|(from, to)| {
            let to = canonical_or_ancestor(to);
            Relocation {
                from: components_keys(&canonical_or_ancestor(from)),
                to_keys: components_keys(&to),
                landed: matches!(fs::symlink_metadata(from), Err(e) if e.kind() == io::ErrorKind::NotFound)
                    && fs::symlink_metadata(&to).is_ok(),
                to,
            }
        })
        .collect();
    let cores = match fs::read_dir(saves_dir) {
        Ok(cores) => cores,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(report),
        Err(e) => return Err(io_error(saves_dir, e)),
    };
    let mut dirs: Vec<PathBuf> = cores
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    if table.is_empty() {
        return Ok(report);
    }
    for dir in dirs {
        relocate_core_dir(&dir, &table, &mut report)?;
    }
    Ok(report)
}

/// One move, `from` already split into comparable components.
struct Relocation {
    from: Vec<Vec<u8>>,
    to: PathBuf,
    /// `to` split like `from`.
    to_keys: Vec<Vec<u8>>,
    /// The move really happened: `from` is gone and `to` exists. A tidying never overwrites, so nothing existed
    /// at `to` (or under it) before.
    landed: bool,
}

/// Canonical form of a path that may be gone: the nearest existing ancestor is canonicalized, the rest appended.
fn canonical_or_ancestor(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut head = path;
    loop {
        if let Ok(real) = fs::canonicalize(head) {
            return rest.iter().rev().fold(real, |acc, name| acc.join(name));
        }
        match (head.parent(), head.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                head = parent;
            }
            _ => return canonical(path),
        }
    }
}

/// Components compared through `registry_key` (case and `\\?\` prefix on Windows).
fn components_keys(path: &Path) -> Vec<Vec<u8>> {
    path.components()
        .map(|c| registry_key(&path_key(Path::new(c.as_os_str()))))
        .collect()
}

/// New raw key of the stored source `raw`, if it is a moved path or lies under a moved folder (longest `from`
/// wins).
fn moved_key(raw: &[u8], table: &[Relocation]) -> Option<Vec<u8>> {
    if raw.is_empty() {
        return None;
    }
    let path = path_from_key(raw);
    let comps = components_keys(&path);
    let hit = table
        .iter()
        .filter(|m| !m.from.is_empty() && comps.starts_with(&m.from))
        .max_by_key(|m| m.from.len())?;
    let mut out = hit.to.clone();
    out.extend(
        path.components()
            .skip(hit.from.len())
            .map(|c| c.as_os_str()),
    );
    let key = path_key(&out);
    (key != raw).then_some(key)
}

/// The stored source `raw` designates `to` (or a path under it) of a move that landed: a file that did not exist
/// before the move, so a record of it can only be a stale one of the moved file (a tidying of an older build that
/// moved only some entries of a shared source).
fn on_landed_target(raw: &[u8], table: &[Relocation]) -> bool {
    if raw.is_empty() {
        return false;
    }
    let comps = components_keys(&path_from_key(raw));
    table
        .iter()
        .any(|m| m.landed && !m.to_keys.is_empty() && comps.starts_with(&m.to_keys))
}

/// Holder of a key while planning moves.
enum Holder {
    /// Entries that stay on the key (their source is the key itself).
    Stayers(Vec<usize>),
    /// An accepted move from this (folded) source.
    Source(Vec<u8>),
}

/// Decides which of the moves `olds[i] -> news[i]` (`None` = stays) are applied. The old keys of the entries that
/// move are released, so chains (A->B, B->C), swaps and case-only changes work. Several entries may share one source
/// (the disks of one zip, each from its own member): they follow it together onto the same key, which is no
/// collision. Staying entries already on the target are no collision either when every one of them is a stale record
/// of the moved file (`stale(holder, mover)`: target that did not exist before the move, same recorded content), as
/// left by a build that moved only some entries of a shared source: the mover joins them. Any other move onto a key
/// held by a different source (an entry that stays, or an earlier accepted move from another source) is refused. A
/// refused entry keeps its old key, which is therefore held again: moves accepted onto it are re-examined, until a
/// fixed point (at most one pass per entry). Invariant: two entries end on the same key if and only if they started
/// from the same source, or one of them is a stale record of the other's moved file. Deterministic: depends only on
/// entry order. `fold` is the comparison key.
fn plan_moves(
    olds: &[&[u8]],
    news: &[Option<Vec<u8>>],
    fold: impl Fn(&[u8]) -> Vec<u8>,
    stale: impl Fn(usize, usize) -> bool,
) -> Vec<bool> {
    let mut applied: Vec<bool> = news.iter().map(Option::is_some).collect();
    loop {
        let mut taken: HashMap<Vec<u8>, Holder> = HashMap::new();
        for (i, o) in olds.iter().enumerate().filter(|(i, _)| !applied[*i]) {
            match taken
                .entry(fold(o))
                .or_insert_with(|| Holder::Stayers(Vec::new()))
            {
                Holder::Stayers(v) => v.push(i),
                Holder::Source(_) => unreachable!("only stayers are inserted here"),
            }
        }
        let mut refused = false;
        for (i, new) in news.iter().enumerate() {
            let (true, Some(new)) = (applied[i], new) else {
                continue;
            };
            let source = fold(olds[i]);
            match taken.entry(fold(new)) {
                hash_map::Entry::Vacant(slot) => {
                    slot.insert(Holder::Source(source));
                }
                hash_map::Entry::Occupied(mut slot) => {
                    let joins = match slot.get() {
                        Holder::Source(s) => *s == source,
                        Holder::Stayers(v) => {
                            *slot.key() == source || v.iter().all(|&h| stale(h, i))
                        }
                    };
                    if joins {
                        slot.insert(Holder::Source(source));
                    } else {
                        applied[i] = false;
                        refused = true;
                    }
                }
            }
        }
        if !refused {
            return applied;
        }
    }
}

/// Names only the target file: the absolute path (user name, verbatim prefix on Windows) stays out of the report.
fn collision_note(key: &[u8]) -> String {
    let path = path_from_key(key);
    let name = path
        .file_name()
        .map_or_else(|| "?".into(), |n| n.to_string_lossy());
    format!("path already used by another identity ({name}), entry left as it is")
}

fn any_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\'])
}

fn relocate_core_dir(
    dir: &Path,
    table: &[Relocation],
    report: &mut RelocateReport,
) -> Result<(), RuntimeError> {
    let registry = dir.join(REGISTRY_NAME);
    let has_registry = fs::symlink_metadata(&registry).is_ok();
    let mut disks: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| io_error(dir, e))?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.ends_with(".disks")
                && !is_hidden_work_name(&name)
                && e.file_type().is_ok_and(|t| t.is_dir())
        })
        .map(|e| e.path())
        .collect();
    disks.sort();
    if !has_registry && disks.is_empty() {
        return Ok(());
    }
    let _lock = RegistryLock::acquire(dir)?;
    if has_registry {
        match read_registry(&registry)? {
            Registry::Unusable(why) => report.skipped.push((
                registry.clone(),
                format!("unusable registry ({why}), left as it is"),
            )),
            Registry::Entries(mut entries) => {
                let mut changed = 0u32;
                let news: Vec<Option<Vec<u8>>> =
                    entries.iter().map(|e| moved_key(&e.path, table)).collect();
                let olds: Vec<&[u8]> = entries.iter().map(|e| e.path.as_slice()).collect();
                // Never joined: an entry holding the target is another game (another save name), even with
                // the same content (identical copies, one deleted by the user before the tidying).
                let ok = plan_moves(&olds, &news, registry_key, |_, _| false);
                for ((e, new), ok) in entries.iter_mut().zip(news).zip(ok) {
                    if let Some(key) = new {
                        if ok {
                            e.path = key;
                            changed += 1;
                        } else {
                            report
                                .skipped
                                .push((registry.clone(), collision_note(&key)));
                        }
                    }
                }
                if changed > 0 {
                    write_registry(&registry, &entries)?;
                    report.registries += 1;
                    report.entries += changed;
                }
            }
        }
    }
    for folder in disks {
        relocate_folder(dir, &folder, table, report)?;
    }
    Ok(())
}

/// Under the lock of the game: a session may be completing the folder, or another window deleting it. One in use is left
/// as it is: the next launch finds it by the content of its sources.
fn relocate_folder(
    dir: &Path,
    folder: &Path,
    table: &[Relocation],
    report: &mut RelocateReport,
) -> Result<(), RuntimeError> {
    let path = folder.join(workcopy::MANIFEST_NAME);
    let mut locks = None;
    loop {
        let mut manifest = match workcopy::inspect(folder, any_name)? {
            DirState::Manifest(manifest) => manifest,
            DirState::Unreadable => {
                let why = "unreadable manifest, left as it is".to_owned();
                report.skipped.push((path, why));
                return Ok(());
            }
            _ => return Ok(()),
        };
        let news: Vec<Option<Vec<u8>>> = manifest
            .entries
            .iter()
            .map(|e| moved_key(e.source_key(), table))
            .collect();
        if news.iter().all(Option::is_none) {
            return Ok(());
        }
        let owner = manifest.seven_zip.as_ref().map(|f| f.game.clone());
        if locks.as_ref().is_none_or(|(of, _)| *of != owner) {
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            let games = owner.clone().map_or_else(
                || possible_games(name.strip_suffix(".disks").unwrap_or(&name)),
                |game| vec![game],
            );
            drop(locks.take());
            let held = match GameLocks::try_acquire(dir, &games, Mode::Exclusive) {
                Attempt::Held(held) => held,
                // Never deleted by another window: as before the locks.
                Attempt::Impossible(_) if owner.is_none() => GameLocks::default(),
                refused => {
                    let why = match refused {
                        Attempt::Busy => "copies in use by another window",
                        _ => "copies cannot be protected by a lock",
                    };
                    report
                        .skipped
                        .push((path, format!("{why}, left as they are")));
                    return Ok(());
                }
            };
            locks = Some((owner, held));
            // Read again under the lock.
            continue;
        }
        let entries = &mut manifest.entries;
        let mut changed = false;
        let olds: Vec<&[u8]> = entries.iter().map(|e| e.source_key()).collect();
        let ok = plan_moves(&olds, &news, registry_key, |h, m| {
            on_landed_target(olds[h], table)
                && entries[h].source_size_crc() == entries[m].source_size_crc()
        });
        for ((e, new), ok) in entries.iter_mut().zip(news).zip(ok) {
            if let Some(key) = new {
                if ok {
                    e.set_source_key(key);
                    changed = true;
                } else {
                    report.skipped.push((path.clone(), collision_note(&key)));
                }
            }
        }
        if changed {
            workcopy::write(folder, &manifest)?;
            report.manifests += 1;
        }
        return Ok(());
    }
}

#[cfg(test)]
mod tests;
