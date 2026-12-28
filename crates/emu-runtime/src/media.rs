//! Removable media of computer systems (ADR 0015, `docs/design/v2.0-atari-st.md` §3.2): multi-disk sets,
//! working copies, generated `.m3u`, disk swapping during a session.
//!
//! Safety rules (reviewed): the user's files are only ever opened for reading; every write goes to
//! `<saves>/<core_id>/<game>[ (n)].disks/` (`WorkingCopy`) or to a private temporary directory (`Direct`), through
//! `write_atomic_with`. Archive entries are untrusted: names reduced to a sanitized base name, sizes bounded by the
//! `content.rs` limits.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fs;
use std::io::{self, BufReader, Read};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use emu_libretro::{DiskControl, DiskControlKind};
use zip::ZipArchive;

use crate::archive::ArchiveError;
use crate::content::{self, ArchiveEntry, Limits, io_error};
use crate::content_dir::ContentDir;
use crate::disc_copy::ExtractedDisc;
use crate::emulator::Emulator;
use crate::error::{RuntimeError, file_name};
use crate::eviction::Room;
use crate::fsname::sanitize_component;
use crate::prepare::{Means, PrepareProgress, extraction_error, is_dos, must_stop};
use crate::saves::{FileMode, game_name_from_str, read_bounded, write_atomic_with};
use crate::sevenz::{Fill, SevenZ, is_cancelled, read_error, write_error};
use crate::work_lock::GameLocks;
use crate::work_note::WorkNote;
use crate::workcopy::{self, Plan, SevenZipEntry};
use drives::Drives;

mod copies;
mod core_copies;
mod core_path;
mod drives;
mod private;

pub(crate) use private::{OneFile, PrivateCopy, PrivateTarget};

pub use copies::{
    FolderSources, WorkFolder, delete_work_folder, reset_work_dir, work_folder_sources,
    work_folders,
};
pub(crate) use copies::{
    check_work_dir, lock_folder, possible_games, recover_alone, remove_folder, sweep,
};
pub(crate) use core_copies::{
    changes_of, copies_of_the_core_in, has_saves_elsewhere, recover, remove_changes, take_back,
    take_back_some,
};
pub(crate) use core_path::for_core;
pub use drives::SecondDrive;

/// Most images accepted in one set (generated playlist, zip with several disks, disk menu additions).
/// Same value as `emu_library::MAX_MEDIA_IMAGES`.
pub const MAX_MEDIA_IMAGES: usize = 32;

/// A user `.m3u` larger than this is refused (same bound as the library scan).
const MAX_PLAYLIST_BYTES: usize = 64 * 1024;

/// What to boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentSpec {
    /// One file, as in 1.0 (zip extraction rules of `content.rs` unchanged). The file is handed to the core as
    /// is: use `Media` with `WorkingCopy` for cores that write into their content.
    File(PathBuf),
    /// Ordered disk set: [`prepare_media`] runs after the core is loaded (it needs the extensions the binary
    /// really accepts, which may differ from its `.info`), then `PreparedMedia::content` is loaded; the other
    /// images are reachable through [`Disks`]. The game name (saves, states) is `MediaSet::name`.
    Media { set: MediaSet, rules: MediaRules },
    /// `retro_load_game(NULL)` (GEM desktop); needs `SET_SUPPORT_NO_GAME`. Game name [`NO_GAME_NAME`].
    NoGame,
    /// Unpacked game folder (DOS, design v4.0 §3.2): never handed over nor written; `load_content` loads its
    /// stored-zip snapshot `snapshot_path(<cache_dir>/<core_id>, name)` (built first if not `Current`, without
    /// progress: run [`crate::snapshot_folder`] beforehand for a progress bar). `name` = `GameIdentity::save_name`.
    /// `start`: 8.3 `exe` / `com` / `bat` at the root of `dir` (case ignored), passed as `<snapshot>.zip#START`;
    /// otherwise [`RuntimeError::InvalidStart`].
    Folder {
        dir: PathBuf,
        name: String,
        start: Option<String>,
    },
    /// `.7z` handed over as a stored `.zip` copy of all its entries (DOS, design v8.1 §3.3):
    /// `zip_copy_path(<cache_dir>/<core_id>, GameIdentity::save_name)`, made by [`crate::prepare_launch`] when it is
    /// absent or out of date. Saves and states follow `archive`.
    ZipCopy { archive: PathBuf },
    /// A CD taken out of `archive` by [`crate::extract_disc`], handed over in place and kept until the core is unloaded.
    /// Saves, options and states follow `archive`.
    ArchivedDisc {
        archive: PathBuf,
        disc: ExtractedDisc,
    },
}

/// Game name (saves, states, working copies of disks added from the menu) of a `ContentSpec::NoGame` session.
pub const NO_GAME_NAME: &str = "no-game";

/// Disk images of one game, in insertion order, as grouped by the library (or one user `.m3u`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaSet {
    /// Game name (ADR 0011 naming): working-copy folder and generated playlist are named after it.
    pub name: String,
    /// Plain images, or `.zip` / `.7z` archives holding images; at most [`MAX_MEDIA_IMAGES`]. May be empty when
    /// `playlist` is set. A single `.m3u` here counts as `playlist`.
    pub images: Vec<PathBuf>,
    /// A user `.m3u`: used as is when the policy is `Direct` and the core has no `m3u_launch` (its entries are
    /// never rewritten); otherwise its entries are copied or referenced and a new playlist is generated with the
    /// white list of `#` lines. Takes precedence over `images`.
    pub playlist: Option<PathBuf>,
    /// Launch text of the game (`[media] launch`, design v5.0 §3.2): CPC command (`RUN"DISC`) or C64 program
    /// name, written into a generated `.m3u` as [`MediaRules::m3u_launch`] says. `None` or empty: 4.0 behaviour.
    /// Printable ASCII, at most 64 characters, no line break; with `M3uLaunch::Program` also no `:` `|` `#`;
    /// with `M3uLaunch::None` any text is refused (`RuntimeError::InvalidLaunch`).
    pub launch: Option<String>,
}

/// How a core takes a launch command from a `.m3u` (`cores.toml` `m3u_launch`, design v5.0 §3.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum M3uLaunch {
    /// No launch command: `MediaSet::launch` is refused; `#COMMAND:` of a user `.m3u` is never copied.
    #[default]
    None,
    /// cap32: first line `#COMMAND:<launch>`; a valid `#COMMAND:` of a user `.m3u` is kept (replaced by `launch`).
    Command,
    /// VICE: first entry `<image>:<launch>`; `#COMMAND:` of a user `.m3u` is never copied (core arguments).
    Program,
}

/// Whether the user's files may be handed to the core (from `emu-assets/data/cores.toml`, `media = …`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaPolicy {
    /// The core never writes to content files (or keeps its own copies, e.g. hatariB): pass them through;
    /// zips the core cannot read are extracted to a private temporary directory as in 1.0.
    Direct,
    /// The core writes into disk images in place (hatari): copy them once into
    /// `<saves>/<core_id>/<game>.disks/` and only ever hand the copies to the core.
    WorkingCopy,
}

/// How several disk images of one set reach the core (`multi_disc` of `cores.toml`, ADR 0020 amendment).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MultiDisc {
    /// Several images: generated `.m3u` (4.0 behaviour).
    #[default]
    Playlist,
    /// Several images: image 0 given to `retro_load_game`, the others appended through the disk control
    /// interface right after loading (tray untouched). Takes no playlist.
    DiskControl,
    /// Every image is prepared, only this one is given to the core and listed in [`PreparedMedia::images`] (added
    /// computers, design v8.6 §5.3). Out of range: [`RuntimeError::InvalidMediaSet`], nothing is written.
    One { index: usize },
}

/// Largest file copied into a working-copy folder (Amiga `.hdf`); see [`MediaRules::max_copy_bytes`].
pub const MAX_COPY_BYTES: u64 = 2 << 30;

/// How the sources of a [`MediaSet`] reach the core (ADR 0017 §6, `docs/design/v3.0-amiga.md` §3.5.1). Each
/// source is evaluated in this order: (1) extension listed in `media_direct`: handed over in place (absolute
/// path), never copied nor extracted, even an archive; (2) otherwise a `.zip` or a `.7z` is inspected whatever extensions
/// the core declares, and extracted when it holds at least one image the core accepts; (3) otherwise `policy`
/// applies (an archive without any accepted image is passed whole when the core declares its extension, refused if not).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaRules {
    /// Default policy of the core (`media` of `emu-assets/data/cores.toml`).
    pub policy: MediaPolicy,
    /// Lower-case extensions without the dot (`media_direct` of `cores.toml`; puae: `ipf`, `lha`).
    pub media_direct: Vec<String>,
    /// A source larger than this is refused (`InvalidMediaSet`) instead of being copied.
    pub max_copy_bytes: u64,
    /// `cores.toml` `m3u_launch`. Anything but `None` also makes every user `.m3u` read back and regenerated
    /// with the white list, under `Direct` too (design v5.0 §3.2, revue V3a, §10 n° 13).
    pub m3u_launch: M3uLaunch,
    /// `cores.toml` `multi_disc`: how several images are given to the core.
    pub multi_disc: MultiDisc,
    /// `Some`: computer added by the user. `None` in [`MediaRules::new`].
    pub added: Option<AddedRules>,
    /// `MultiDisc::One` with working copies: name the chosen image must have, as [`archived_disk_names`] gives it (its
    /// file name out of an archive); another one is [`RuntimeError::DiskChanged`], nothing is written. `None`: any.
    pub one_name: Option<String>,
    /// `Some`: core with two drives. `None` in [`MediaRules::new`].
    pub second_drive: Option<SecondDrive>,
}

/// Rules of the archives of an added computer (design v8.6 §5.3): the disk images, else the first accepted entry; what
/// macOS adds and empty files are ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedRules {
    /// Those of the definition of the machine: the core may accept more, which the library does not count.
    pub extensions: Vec<String>,
    /// `emu_library::DISK_IMAGE_EXTENSIONS`, handed over by the interface: this crate does not depend on the library.
    pub disk_images: Vec<String>,
}

impl MediaRules {
    /// No direct extension, [`MAX_COPY_BYTES`].
    pub fn new(policy: MediaPolicy) -> Self {
        Self {
            policy,
            media_direct: Vec::new(),
            max_copy_bytes: MAX_COPY_BYTES,
            m3u_launch: M3uLaunch::None,
            multi_disc: MultiDisc::Playlist,
            added: None,
            one_name: None,
            second_drive: None,
        }
    }

    /// A user `.m3u` is handed over as it is, unless it lists a `.7z` to extract.
    fn passes_playlists(&self) -> bool {
        self.policy == MediaPolicy::Direct && self.m3u_launch == M3uLaunch::None
    }

    /// The source's extension is in `media_direct` (case ignored): it is handed over in place. Never for an added
    /// computer.
    fn is_direct(&self, path: &Path) -> bool {
        self.added.is_none()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| accepts_ext(&self.media_direct, e))
    }
}

/// Result of [`prepare_media`].
#[derive(Debug, Clone)]
pub struct PreparedMedia {
    /// File given to `retro_load_game`: the single image, the user playlist, or a generated `.m3u`.
    pub content: PathBuf,
    /// Images actually seen by the core, in order (working copies when `WorkingCopy`).
    pub images: Vec<PathBuf>,
    /// `WorkingCopy` only: `<saves>/<core_id>/<game>.disks`, or `<game> (n).disks` when the first folder holds
    /// copies of other files (see [`WorkDirNotice`]). This is the folder [`reset_work_dir`] must be given.
    pub work_dir: Option<PathBuf>,
    /// Set when this preparation had to start new copies in a suffixed folder instead of `<game>.disks`
    /// (only at that launch; the next ones reuse the new folder silently). The UI should tell the player.
    pub notice: Option<WorkDirNotice>,
    /// `#` lines of a user `.m3u` dropped by the white list (design v5.0 §3.2; `#EXTM3U` not counted): the OSD
    /// says so once.
    pub dropped_lines: u32,
    /// `Direct` only: private directory holding extracted zip entries and the generated playlist. Removed when
    /// the last clone is dropped, so keep this value alive as long as the core may read the files.
    pub(crate) temp_dir: Option<Arc<ContentDir>>,
    /// The working copies are in `temp_dir` ([`crate::UnprotectedCopy::UseTemporary`]): nothing written is kept, for
    /// the disks added from the menu too.
    pub(crate) unprotected: bool,
    pub(crate) drives: Box<Drives>,
}

/// Why new working copies were started in a suffixed folder ([`PreparedMedia::notice`]). The older copies, and
/// the progress they hold, are never modified nor deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkDirNotice {
    /// A source file of this set has another content than when its copies were made (image replaced, e.g. by a
    /// fixed dump), or the set lost a disk: the progress made on the previous copies stays in `previous`.
    SourceChanged { previous: PathBuf },
    /// `<game>.disks` holds the copies of other files with the same game name (`Jeu1/disk1.st`, `Jeu2/disk1.st`).
    SameName,
}

impl PartialEq for PreparedMedia {
    fn eq(&self, other: &Self) -> bool {
        self.content == other.content
            && self.images == other.images
            && self.work_dir == other.work_dir
            && self.notice == other.notice
            && self.dropped_lines == other.dropped_lines
    }
}

impl Eq for PreparedMedia {}

impl PreparedMedia {
    /// Private temporary directory of a `Direct` set, if one was needed.
    pub fn temp_dir(&self) -> Option<&Path> {
        self.temp_dir.as_deref().map(ContentDir::path)
    }
}

/// `<saves>/<core_id>/<game>.disks` for the sanitized game name.
fn work_dir_for(saves_core_dir: &Path, game: &str) -> PathBuf {
    work_dir_candidate(saves_core_dir, &game_name_from_str(game), 1)
}

/// `n`-th working-copy folder of an already sanitized game name: `<game>.disks`, then `<game> (n).disks`.
fn work_dir_candidate(saves_core_dir: &Path, game: &str, n: u32) -> PathBuf {
    if n <= 1 {
        saves_core_dir.join(format!("{game}.disks"))
    } else {
        saves_core_dir.join(format!("{game} ({n}).disks"))
    }
}

/// Copies / extracts / writes the playlist as `rules` require. Never modifies the files of `set`.
///
/// The lock on the working copies is released before returning: the result says what a launch would use, a launch goes
/// through [`crate::prepare_launch`] or `Emulator::load_content_as`, which keep it.
///
/// `saves_core_dir` = `<saves>/<core_id>`. Working copies are created only when absent (an existing copy holds
/// the player's progress and is reused); every write is atomic (`write_atomic`).
///
/// Each source (image of the set, or entry of a user `.m3u`) is evaluated in the order of design v3.0 §3.5.1:
/// (1) extension in `media_direct`: referenced in place by its absolute path, never copied nor extracted, even a
/// zip; (2) otherwise a `.zip` or a `.7z` is inspected (list of files only) whatever extensions the core declares, and
/// its entries the core accepts (other than `zip`, `7z`, `m3u`) are extracted into the working-copy folder
/// (`WorkingCopy`) or a private temporary directory (`Direct`); (3) otherwise the policy applies: a plain file is
/// copied (`WorkingCopy`, at most `max_copy_bytes`, else `InvalidMediaSet`) or referenced in place (`Direct`); a
/// zip holding no accepted image is handed over whole when the core declares `zip` (copied under
/// `WorkingCopy`, in place under `Direct`) and refused otherwise (`NoContentInArchive`).
///
/// A `.7z` alone in the set and holding only cartridges is no disk: its first one goes to the private temporary
/// directory whatever the policy, without any working copy (ADR 0027).
///
/// Working-copy folder (`workcopy.rs` for the identity of a source): `<game>.disks`, `<game> (2).disks`, … are
/// examined in order and the first one whose manifest records copies of this set's sources is used; a folder
/// is compatible when each copy recorded there for a set (and still present) has an identical source in this
/// set (new disks of the set are simply added). Otherwise the copies are started in the first free candidate
/// and [`PreparedMedia::notice`] says why: progress is never overwritten nor handed to another game. A folder
/// without manifest (made by an earlier version) is adopted as is by the first set prepared into it, which
/// then records its sources: its origin cannot be known, so this is the earlier behaviour, once. A link or a
/// file in place of a folder, an unreadable manifest, or a link in place of a copy is never used. Zip entries
/// are read with the limits of `content.rs`; entry names are never used as paths (sanitised with `fsname`),
/// links and folders inside an archive are skipped. A `WorkingCopy` set whose sources are all direct needs no
/// folder: like `Direct`, its playlist (if any) goes to a private temporary directory.
///
/// Generated `.m3u`: names relative to its own folder for copies, absolute paths for everything else. When it
/// is made from a user `.m3u`, only white-listed `#` lines are kept, at their place (`#SAVEDISK:`, `#LABEL:`),
/// as is the `|label` of an entry that gives exactly one image; any other `#` line is a comment and is dropped
/// and counted in [`PreparedMedia::dropped_lines`] (`#COMMAND:` included, except a valid one for
/// `M3uLaunch::Command` without `MediaSet::launch`). A user `.m3u` under `Direct` is handed over untouched (2.0)
/// only when `rules.m3u_launch` is `None`; otherwise it is regenerated in the private temporary directory.
///
/// `MediaSet::launch` (design v5.0 §3.2): validated first ([`RuntimeError::InvalidLaunch`]); when set, a
/// playlist is always generated, even for one image: `#COMMAND:<launch>` as first line (`Command`) or
/// `<image>:<launch>` as first entry (`Program`). Out of disk space: [`RuntimeError::DiskFull`], the partial
/// file is removed.
pub fn prepare_media(
    set: &MediaSet,
    rules: &MediaRules,
    accepted_extensions: &[String],
    saves_core_dir: &Path,
) -> Result<PreparedMedia, RuntimeError> {
    let gate = Mutex::new(());
    prepare_media_with(
        set,
        rules,
        accepted_extensions,
        saves_core_dir,
        Limits::DEFAULT,
        &Means::direct(&crate::content_dir::system_temp_dir(), &gate),
    )
    .map(|(media, _)| media)
}

/// Names of the images an added computer gets out of a `.zip` or `.7z`, in launch order: `MultiDisc::One` counts in it.
/// Nothing is extracted. Empty: the core gets the archive whole. Blocks: never call it for a `.7z` on the interface
/// thread.
pub fn archived_disk_names(
    archive: &Path,
    accepted_extensions: &[String],
    rules: &AddedRules,
) -> Result<Vec<String>, RuntimeError> {
    let gate = Mutex::new(());
    let means = Means::direct(Path::new(""), &gate);
    let exts = accepted_extensions;
    let max = MAX_MEDIA_IMAGES;
    match archive_images(archive, exts, Limits::DEFAULT, max, Some(rules), &means)? {
        Some((_, entries)) if entries.len() > max => Err(too_many()),
        Some((_, entries)) => Ok(entries.into_iter().map(|e| e.name).collect()),
        None if accepts_ext(exts, ext_of(archive)) => Ok(Vec::new()),
        None => Err(RuntimeError::NoContentInArchive(archive.to_path_buf())),
    }
}

/// The locks protect the working copies: to be held for as long as the core may use them.
pub(crate) fn prepare_media_with(
    set: &MediaSet,
    rules: &MediaRules,
    exts: &[String],
    saves_core_dir: &Path,
    limits: Limits,
    means: &Means<'_>,
) -> Result<(PreparedMedia, GameLocks), RuntimeError> {
    prepare_media_inner(set, rules, exts, saves_core_dir, limits, means).map_err(disk_full)
}

/// The user playlist of the set.
fn playlist_of(set: &MediaSet) -> Option<&Path> {
    set.playlist
        .as_deref()
        .or_else(|| match set.images.as_slice() {
            [only] if is_playlist(only) => Some(only),
            _ => None,
        })
}

/// Whether a `.7z` of the set (or of its playlist) has to be opened. Reads nothing but the playlist.
pub(crate) fn lists_7z(set: &MediaSet, rules: &MediaRules, exts: &[String]) -> bool {
    let opened = |path: &PathBuf| has_ext(path, "7z") && !rules.is_direct(path);
    match playlist_of(set) {
        // Handed over as it is to a core that opens the archives itself.
        Some(_) if rules.passes_playlists() && accepts_ext(exts, "7z") => false,
        Some(playlist) => parse_playlist(playlist).is_ok_and(|entries| entries.iter().any(opened)),
        None => set.images.iter().any(opened),
    }
}

fn prepare_media_inner(
    set: &MediaSet,
    rules: &MediaRules,
    exts: &[String],
    saves_core_dir: &Path,
    limits: Limits,
    means: &Means<'_>,
) -> Result<(PreparedMedia, GameLocks), RuntimeError> {
    let game = game_name_from_str(&set.name);
    let playlist = playlist_of(set);
    if playlist.is_none() && set.images.is_empty() {
        return Err(RuntimeError::InvalidMediaSet("no disk image".into()));
    }
    if set.images.len() > MAX_MEDIA_IMAGES {
        return Err(too_many());
    }
    let launch = validate_launch(set.launch.as_deref(), rules.m3u_launch)?;
    if rules.multi_disc == MultiDisc::DiskControl {
        if set.playlist.is_some() || set.images.iter().any(|p| is_playlist(p)) {
            return Err(RuntimeError::InvalidMediaSet(
                "multi_disc = disk_control does not take a .m3u playlist".into(),
            ));
        }
        if rules.policy == MediaPolicy::Direct && launch.is_none() && set.images.len() > 1 {
            return prepare_disk_control(set, rules, exts, limits, means).map(unlocked);
        }
    }

    // A core declaring `m3u_launch` never gets a user `.m3u` as is: it may carry a `#COMMAND:` (VICE: core
    // arguments). It is read back with the white list and regenerated below, as is one that lists a `.7z` to extract.
    if rules.passes_playlists()
        && !lists_7z(set, rules, exts)
        && let Some(playlist) = playlist
    {
        if let Ok(bytes) = read_bounded(playlist, MAX_PLAYLIST_BYTES) {
            check_no_path_list(playlist, &String::from_utf8_lossy(&bytes))?;
        }
        // Handed over untouched; the entries are only listed for the disk menu.
        let images = parse_playlist(playlist).unwrap_or_else(|e| {
            tracing::warn!("cannot list the disks of {}: {e}", playlist.display());
            Vec::new()
        });
        return Ok(unlocked(PreparedMedia {
            content: playlist.to_path_buf(),
            images,
            work_dir: None,
            notice: None,
            dropped_lines: 0,
            temp_dir: None,
            unprotected: false,
            drives: Box::default(),
        }));
    }

    let layout = playlist
        .map(|p| read_playlist_for(p, rules.m3u_launch, launch.is_some()))
        .transpose()?;
    let dropped_lines = layout.as_ref().map_or(0, |l| l.dropped);
    if dropped_lines > 0 {
        tracing::warn!(
            dropped_lines,
            "`#` lines of the user playlist not passed to the core"
        );
    }
    let shape = Shape {
        layout: layout.as_ref(),
        launch: launch.map(|text| (rules.m3u_launch, text)),
        one: match rules.multi_disc {
            MultiDisc::One { index } => Some(index),
            MultiDisc::DiskControl if rules.policy == MediaPolicy::WorkingCopy => {
                launch.is_none().then_some(0)
            }
            MultiDisc::DiskControl | MultiDisc::Playlist => None,
        },
    };
    let sources = match &layout {
        Some(layout) => layout.entries(),
        None => set.images.clone(),
    };
    check_no_path_list_in(&sources)?;
    if let ([only], None, None) = (sources.as_slice(), &layout, launch)
        && rules.added.is_none()
        && has_ext(only, "7z")
        && !rules.is_direct(only)
        && let Some(media) = cartridge_of_7z(only, rules, exts, limits, means)?
    {
        return Ok(unlocked(media));
    }
    check_archives(&sources, rules, exts, limits, means)?;
    let all_direct = sources.iter().all(|s| rules.is_direct(s));
    if rules.policy == MediaPolicy::WorkingCopy && !all_direct {
        let (prepared, locks) = copies::Wanted {
            game: &game,
            sources: &sources,
            shape,
            rules,
            exts,
            saves_core_dir,
            limits,
            means,
            check_space: rules.added.is_some(),
        }
        .prepare()?;
        let prepared = PreparedMedia {
            dropped_lines,
            ..prepared
        };
        return Ok((only_chosen(prepared, rules), locks));
    }
    // `Direct`, or only direct sources: nothing is copied, a playlist goes to a private temporary directory.
    let mut stage = Stage::new(MediaPolicy::Direct, rules, exts, limits, means);
    let mut archives = Vec::new();
    let mut ranges = Vec::with_capacity(sources.len());
    for source in &sources {
        let start = stage.images.len();
        stage.add_source(source, MAX_MEDIA_IMAGES, &mut archives)?;
        ranges.push(start..stage.images.len());
    }
    check_chosen(shape.one, stage.images.len())?;
    stage.run(&mut archives)?;
    let content = stage.content(&game, shape, &ranges)?;
    let prepared = PreparedMedia {
        dropped_lines,
        ..stage.into_media(content)
    };
    Ok(unlocked(only_chosen(prepared, rules)))
}

/// Refuses an archive with nothing but files that name other disks: a core that reads the format would get it whole, as
/// any archive that cannot be used. Opens only those of a core that takes both.
fn check_archives(
    sources: &[PathBuf],
    rules: &MediaRules,
    exts: &[String],
    limits: Limits,
    means: &Means<'_>,
) -> Result<(), RuntimeError> {
    if !PATH_LIST_EXTENSIONS.iter().any(|x| accepts_ext(exts, x)) {
        return Ok(());
    }
    for source in sources.iter().filter(|s| !rules.is_direct(s)) {
        if !archive_kind(source).is_some_and(|kind| accepts_ext(exts, kind)) {
            continue;
        }
        let added = rules.added.as_ref();
        match archive_images(source, exts, limits, MAX_MEDIA_IMAGES, added, means) {
            Err(e @ RuntimeError::InvalidMediaSet(_)) => return Err(e),
            Err(e) if must_stop(&e) => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// `MultiDisc::One`: the core knows no other image, so none is listed.
fn only_chosen(media: PreparedMedia, rules: &MediaRules) -> PreparedMedia {
    if !matches!(rules.multi_disc, MultiDisc::One { .. }) {
        return media;
    }
    PreparedMedia {
        images: vec![media.content.clone()],
        ..media
    }
}

fn check_chosen(one: Option<usize>, images: usize) -> Result<(), RuntimeError> {
    match one {
        Some(index) if index >= images => Err(RuntimeError::InvalidMediaSet(format!(
            "no disk {} (the game has {images})",
            index.saturating_add(1)
        ))),
        _ => Ok(()),
    }
}

/// No working copy, so nothing to lock.
fn unlocked(media: PreparedMedia) -> (PreparedMedia, GameLocks) {
    (media, GameLocks::default())
}

/// Cartridges of the computers (C64, MSX, Amstrad Plus), never disks. In lower case. `rom` is also used by consoles.
pub const CARTRIDGE_EXTENSIONS: [&str; 5] = ["crt", "cpr", "mx1", "mx2", "rom"];

pub(crate) fn is_computer_cartridge(name: &str) -> bool {
    CARTRIDGE_EXTENSIONS
        .iter()
        .any(|x| has_ext(Path::new(name), x))
}

/// Whether the core runs a computer with cartridges of its own. `rom` does not tell: consoles have some too.
pub(crate) fn takes_computer_cartridges(exts: &[String]) -> bool {
    CARTRIDGE_EXTENSIONS
        .iter()
        .any(|x| *x != "rom" && accepts_ext(exts, x))
}

/// The first cartridge of a `.7z` whose accepted entries are all cartridges; `None` for any other archive, or one that
/// cannot be read: left to the rules of the disks, which say why.
fn cartridge_of_7z(
    path: &Path,
    rules: &MediaRules,
    exts: &[String],
    limits: Limits,
    means: &Means<'_>,
) -> Result<Option<PreparedMedia>, RuntimeError> {
    let (archive, entries) = match archive_images(path, exts, limits, MAX_MEDIA_IMAGES, None, means)
    {
        Ok(Some(found)) => found,
        Err(e) if must_stop(&e) => return Err(e),
        Ok(None) | Err(_) => return Ok(None),
    };
    if !entries.iter().all(|e| is_computer_cartridge(&e.name)) {
        return Ok(None);
    }
    // In the order of the archive, as for a console.
    let Some(entry) = entries.iter().min_by_key(|e| e.index) else {
        return Ok(None);
    };
    let mut stage = Stage::new(MediaPolicy::Direct, rules, exts, limits, means);
    let (content, _) = stage.allocate(0, path, Some(entry))?;
    stage.run(&mut [Some(archive)])?;
    Ok(Some(stage.into_media(content)))
}

/// `MultiDisc::DiskControl`: no playlist; the first image is the content, `images` lists them all.
fn prepare_disk_control(
    set: &MediaSet,
    rules: &MediaRules,
    exts: &[String],
    limits: Limits,
    means: &Means<'_>,
) -> Result<PreparedMedia, RuntimeError> {
    let mut stage = Stage::new(MediaPolicy::Direct, rules, exts, limits, means);
    let mut archives = Vec::new();
    for source in &set.images {
        stage.add_source(source, MAX_MEDIA_IMAGES, &mut archives)?;
    }
    stage.run(&mut archives)?;
    let content = stage
        .images
        .first()
        .cloned()
        .ok_or_else(|| RuntimeError::InvalidMediaSet("no disk image".into()))?;
    Ok(stage.into_media(content))
}

/// An I/O error meaning "no space left" (or quota exceeded) becomes [`RuntimeError::DiskFull`].
/// `write_atomic_with` has already removed the partial file.
fn disk_full(err: RuntimeError) -> RuntimeError {
    match err {
        RuntimeError::Io { path, source }
            if matches!(
                source.kind(),
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
            ) =>
        {
            tracing::warn!("disk full while writing {}", copy_name(&path));
            RuntimeError::DiskFull { path }
        }
        other => other,
    }
}

fn copy_name(copy: &Path) -> String {
    copy.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// What a generated playlist holds besides the images: the kept lines and labels of a user playlist, and the
/// validated launch text with the way the core takes it.
#[derive(Debug, Clone, Copy)]
struct Shape<'a> {
    layout: Option<&'a UserPlaylist>,
    launch: Option<(M3uLaunch, &'a str)>,
    /// The core gets this image, never a playlist.
    one: Option<usize>,
}

/// A name `disk_file_name` could have produced (manifests are read back from disk).
pub(crate) fn is_disk_file_name(name: &str) -> bool {
    disk_file_name(name) == name
}

pub(crate) fn too_many() -> RuntimeError {
    RuntimeError::InvalidMediaSet(format!("more than {MAX_MEDIA_IMAGES} disk images"))
}

pub(crate) fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// A user playlist: `.m3u`, or `.m3u8` (same format, UTF-8 by definition; DOS, design v4.0 §10 n° 14).
pub(crate) fn is_playlist(path: &Path) -> bool {
    has_ext(path, "m3u") || has_ext(path, "m3u8")
}

pub(crate) fn accepts_ext(exts: &[String], ext: &str) -> bool {
    exts.iter().any(|e| e.eq_ignore_ascii_case(ext))
}

/// Single safe file name for a disk copy; a leading `#` would turn a playlist line into a comment.
fn disk_file_name(raw: &str) -> String {
    let mut name = sanitize_component(raw, 200);
    if name.starts_with('#') {
        name.replace_range(..1, "_");
    }
    if name.is_empty() {
        "disk".to_owned()
    } else {
        name
    }
}

/// Some cores cut a longer path (px68k: 255 bytes). With room for the `(n)` of the folder and of the name.
const MAX_COPY_PATH: usize = 240;

/// `name` with a shorter stem when its path in `dir` would be too long; as it is when `dir` alone leaves no room.
fn short_name(dir: &Path, name: &str) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) => (stem, format!(".{ext}")),
        None => (name, String::new()),
    };
    let room = MAX_COPY_PATH.saturating_sub(dir.as_os_str().len() + 1 + ext.len());
    if stem.len() <= room || room < 8 {
        return name.to_owned();
    }
    let end = (0..=room).rev().find(|&i| stem.is_char_boundary(i));
    format!("{}{ext}", stem[..end.unwrap_or(0)].trim_end())
}

/// Destination of the images of one set (or of one disk added from the menu). The names are given first, in the order
/// of the images; the files are written afterwards ([`Stage::run`]), so that a `.7z` is decoded once.
struct Stage<'a> {
    policy: MediaPolicy,
    exts: &'a [String],
    /// `MediaRules::media_direct`: referenced in place.
    media_direct: &'a [String],
    added: Option<&'a AddedRules>,
    /// `MediaRules::max_copy_bytes`: largest whole file copied. The sum of what the stage writes is bounded by it too,
    /// so an archive of many large entries cannot fill the disk.
    max_copy: u64,
    /// Announced sizes of the files to write.
    reserved: u64,
    /// Bytes really written.
    written: u64,
    limits: Limits,
    means: &'a Means<'a>,
    /// `WorkingCopy`: an existing folder.
    work_dir: PathBuf,
    temp_dir: Option<Arc<ContentDir>>,
    images: Vec<PathBuf>,
    /// Lower-cased names already given in the destination folder (case-insensitive filesystems).
    used: HashSet<String>,
    /// Never adopt a file already on disk (it may be another source's working copy).
    fresh: bool,
    jobs: Vec<Job>,
    /// New files written so far.
    made: Vec<PathBuf>,
}

/// One file to write.
struct Job {
    /// Position of the source among the archives given to [`Stage::run`].
    src: usize,
    source: PathBuf,
    /// Of the archive `source`; `None`: the whole file.
    entry: Option<ArchiveEntry>,
    dest: PathBuf,
}

impl<'a> Stage<'a> {
    fn new(
        policy: MediaPolicy,
        rules: &'a MediaRules,
        exts: &'a [String],
        limits: Limits,
        means: &'a Means<'a>,
    ) -> Self {
        Self {
            policy,
            exts,
            media_direct: &rules.media_direct,
            added: rules.added.as_ref(),
            max_copy: rules.max_copy_bytes,
            reserved: 0,
            written: 0,
            limits,
            means,
            work_dir: PathBuf::new(),
            temp_dir: None,
            images: Vec::new(),
            used: HashSet::new(),
            fresh: false,
            jobs: Vec::new(),
            made: Vec::new(),
        }
    }

    fn into_media(self, content: PathBuf) -> PreparedMedia {
        PreparedMedia {
            content,
            images: self.images,
            work_dir: None,
            notice: None,
            dropped_lines: 0,
            temp_dir: self.temp_dir,
            unprotected: false,
            drives: Box::default(),
        }
    }

    /// Folder receiving copies and extracted entries.
    fn dest_dir(&mut self) -> Result<PathBuf, RuntimeError> {
        match self.policy {
            MediaPolicy::WorkingCopy => Ok(self.work_dir.clone()),
            MediaPolicy::Direct => {
                if self.temp_dir.is_none() {
                    let parent = self.means.temp_root;
                    self.temp_dir = Some(Arc::new(
                        ContentDir::new_in(parent).map_err(|e| io_error(parent, e))?,
                    ));
                }
                Ok(self
                    .temp_dir
                    .as_deref()
                    .map(|d| d.path().to_path_buf())
                    .unwrap_or_default())
            }
        }
    }

    /// Unique destination for `name`; a clash (two `Disk 1.st` from different folders) gets a numeric prefix
    /// derived from the position, so the same set maps to the same files at every launch.
    ///
    /// An existing file is adopted only when its size is `size` (a legacy folder may hold another game's disk).
    fn dest_path(&mut self, name: &str, size: u64) -> Result<PathBuf, RuntimeError> {
        let dir = self.dest_dir()?;
        let short = short_name(&dir, name);
        // Not another name for a copy that a folder without manifest has.
        let name = match exists(&dir.join(name)) {
            Ok(true) => name,
            _ => &short,
        };
        let mut candidate = name.to_owned();
        let mut n = self.images.len() + 1;
        loop {
            let free = !self.used.contains(&candidate.to_lowercase())
                && match fs::symlink_metadata(dir.join(&candidate)) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        !core_copies::has_older_changes(&dir, &candidate)?
                    }
                    Err(e) => return Err(io_error(&dir.join(&candidate), e)),
                    // An existing copy is adopted (never during a session, never a link or a folder).
                    Ok(meta) => meta.is_file() && !self.fresh && meta.len() == size,
                };
            if free {
                self.used.insert(candidate.to_lowercase());
                break;
            }
            candidate = disk_file_name(&format!("{n:02} {name}"));
            n += 1;
        }
        Ok(dir.join(candidate))
    }

    fn push(&mut self, image: PathBuf) -> Result<(), RuntimeError> {
        if self.images.len() >= MAX_MEDIA_IMAGES {
            return Err(too_many());
        }
        self.images.push(image);
        Ok(())
    }

    /// Absolute path of a file handed over where it is (never written by us).
    fn push_in_place(&mut self, source: &Path) -> Result<(), RuntimeError> {
        let meta = fs::metadata(source).map_err(|e| io_error(source, e))?;
        if !meta.is_file() {
            return Err(RuntimeError::InvalidMediaSet(format!(
                "{} is not a file",
                file_name(source)
            )));
        }
        // Absolute so that a generated playlist in another folder still finds it.
        let path = std::path::absolute(source).map_err(|e| io_error(source, e))?;
        self.push(path)
    }

    /// One source under `Direct`, in the order of design v3.0 §3.5.1 (see [`prepare_media`]); an archive gives at most
    /// `max_per_archive` images (more than [`MAX_MEDIA_IMAGES`] in a set is an error). Opened archives join `archives`,
    /// for [`Self::run`].
    fn add_source(
        &mut self,
        source: &Path,
        max_per_archive: usize,
        archives: &mut Vec<Option<OpenArchive<'a>>>,
    ) -> Result<(), RuntimeError> {
        if accepts_ext(self.media_direct, ext_of(source)) {
            return self.push_in_place(source);
        }
        if let Some(kind) = archive_kind(source) {
            let room = MAX_MEDIA_IMAGES
                .saturating_sub(self.images.len())
                .min(max_per_archive);
            let whole = accepts_ext(self.exts, kind);
            let (exts, limits, added) = (self.exts, self.limits, self.added);
            match archive_images(source, exts, limits, room, added, self.means) {
                Ok(Some((archive, entries))) => {
                    if entries.len() > room && max_per_archive == MAX_MEDIA_IMAGES {
                        return Err(too_many());
                    }
                    let src = archives.len();
                    archives.push(Some(archive));
                    for entry in entries.iter().take(room) {
                        self.allocate(src, source, Some(entry))?;
                    }
                    return Ok(());
                }
                // No image inside: a core reading the format gets the archive whole (step 3).
                Ok(None) if whole => {}
                Ok(None) => return Err(RuntimeError::NoContentInArchive(source.to_path_buf())),
                Err(e) if must_stop(&e) => return Err(e),
                // Invariant (2.0 behaviour kept): an archive refused by the inspection (too many entries, too large,
                // corrupt) is still handed over whole when the core reads its format; it does its own parsing.
                Err(e) if whole => {
                    tracing::warn!(
                        "archive not inspected ({}): handed over whole, the core reads it",
                        e.without_path()
                    );
                }
                Err(e) => return Err(e),
            }
        }
        self.push_in_place(source)
    }

    /// Next image: a copy of `source`, or of its `entry`. Returns its path and the position of its job; no job when an
    /// existing file is adopted (`!fresh` only).
    fn allocate(
        &mut self,
        src: usize,
        source: &Path,
        entry: Option<&ArchiveEntry>,
    ) -> Result<(PathBuf, Option<usize>), RuntimeError> {
        let (name, size) = match entry {
            Some(entry) => (disk_file_name(&entry.name), entry.declared),
            None => (
                disk_file_name(&source.file_name().unwrap_or_default().to_string_lossy()),
                file_size(source)?,
            ),
        };
        let dest = self.dest_path(&name, size)?;
        let job = if self.policy == MediaPolicy::Direct || !exists(&dest)? {
            Some(self.queue(src, source, entry, size, dest.clone())?)
        } else {
            None
        };
        self.push(dest.clone())?;
        Ok((dest, job))
    }

    /// Refused when the set would exceed `max_copy` in total (same error as one oversized file).
    fn queue(
        &mut self,
        src: usize,
        source: &Path,
        entry: Option<&ArchiveEntry>,
        size: u64,
        dest: PathBuf,
    ) -> Result<usize, RuntimeError> {
        let total = self.reserved.saturating_add(size);
        if total > self.max_copy {
            return Err(copy_too_large(source, total, self.max_copy));
        }
        self.reserved = total;
        self.jobs.push(Job {
            src,
            source: source.to_path_buf(),
            entry: entry.cloned(),
            dest,
        });
        Ok(self.jobs.len() - 1)
    }

    /// To be called before [`Self::run`] for copies that stay: deletes older ones if what is about to come out of `.7z`
    /// files does not fit in the cache with them.
    fn make_room(&self, archives: &[Option<OpenArchive<'_>>]) -> Result<(), RuntimeError> {
        let from_7z = |job: &&Job| {
            job.entry.is_some()
                && matches!(archives.get(job.src), Some(Some(archive)) if archive.is_7z())
        };
        match (self.means.room, self.jobs.iter().find(from_7z)) {
            (Some(room), Some(job)) => room
                .make(self.reserved, 0, Some(&self.work_dir), self.means.cancel)
                .map(|total| self.means.note_over_limit(total))
                .map_err(|e| extraction_error(&job.source, e)),
            _ => Ok(()),
        }
    }

    /// Writes the queued files. `archives[src]`: the archives of the jobs. Returns, for each job, what came out of a
    /// `.7z`.
    fn run(
        &mut self,
        archives: &mut [Option<OpenArchive<'_>>],
    ) -> Result<Vec<Option<SevenZipEntry>>, RuntimeError> {
        let jobs = std::mem::take(&mut self.jobs);
        let mut extracted = vec![None; jobs.len()];
        // Jobs of each `.7z`.
        let mut solid: Vec<(usize, Vec<usize>)> = Vec::new();
        for (i, job) in jobs.iter().enumerate() {
            if is_cancelled(self.means.cancel) {
                return Err(extraction_error(&job.source, ArchiveError::Cancelled));
            }
            match (
                &job.entry,
                archives.get_mut(job.src).and_then(Option::as_mut),
            ) {
                (Some(_), Some(OpenArchive::SevenZ(_))) => {
                    match solid.iter_mut().find(|(src, _)| *src == job.src) {
                        Some((_, picked)) => picked.push(i),
                        None => solid.push((job.src, vec![i])),
                    }
                    continue;
                }
                (Some(entry), Some(OpenArchive::Zip(archive))) => {
                    self.extract_zip_entry(archive, &job.source, entry, &job.dest)?;
                }
                (Some(_), Some(OpenArchive::Extracted(file))) => {
                    let copied = write_7z_entry(&job.dest, &mut |out| copy_out(file, out))
                        .map_err(|e| extraction_error(&job.source, e))?;
                    extracted[i] = Some(copied);
                }
                _ => {
                    self.written +=
                        copy_file(&job.source, &job.dest, self.max_copy, self.means.cancel)?;
                    tracing::info!("working copy of {} created", copy_name(&job.source));
                }
            }
            self.made.push(job.dest.clone());
        }
        if solid.is_empty() {
            return Ok(extracted);
        }
        let first = &jobs[solid[0].1[0]].source;
        let _held = self
            .means
            .hold_gate()
            .map_err(|e| extraction_error(first, e))?;
        let mut passes = Vec::with_capacity(solid.len());
        for (src, picked) in &solid {
            let wanted: Vec<&ArchiveEntry> = picked
                .iter()
                .filter_map(|&i| jobs[i].entry.as_ref())
                .collect();
            if let Some(Some(OpenArchive::SevenZ(archive))) = archives.get(*src) {
                let size = archive
                    .pass_size(&wanted)
                    .map_err(|e| extraction_error(&jobs[picked[0]].source, e))?;
                passes.push((*src, picked, wanted, size));
            }
        }
        let total = passes.iter().map(|(.., size)| size).sum();
        let mut before = 0;
        for (src, picked, wanted, size) in passes {
            if let Some(Some(OpenArchive::SevenZ(archive))) = archives.get_mut(src) {
                let means = self.means;
                let mut report = |done, k: usize| {
                    (means.progress)(PrepareProgress {
                        done: before + done,
                        total,
                        entry: &wanted[k].name,
                    });
                };
                let mut write = |k: usize, fill: &mut Fill<'_>| {
                    let dest = &jobs[picked[k]].dest;
                    extracted[picked[k]] = Some(write_7z_entry(dest, fill)?);
                    self.made.push(dest.clone());
                    Ok(())
                };
                archive
                    .extract_each(&wanted, &mut write, &mut report)
                    .map_err(|e| extraction_error(&jobs[picked[0]].source, e))?;
            }
            before += size;
        }
        Ok(extracted)
    }

    fn extract_zip_entry(
        &mut self,
        archive: &mut UserZip,
        zip: &Path,
        entry: &ArchiveEntry,
        dest: &Path,
    ) -> Result<(), RuntimeError> {
        let mut failure = None;
        let mut extracted = 0;
        // An entry lying about its size is cut by the remaining budget, not only by `max_size`.
        let bound = self
            .limits
            .max_size
            .min(self.max_copy.saturating_sub(self.written));
        let written = write_atomic_with(dest, FileMode::Default, |file| {
            content::copy_entry(archive, zip, entry, bound, file, dest)
                .map(|n| extracted = n)
                .map_err(|e| {
                    failure = Some(e);
                    io::Error::other("zip entry not extracted")
                })
        });
        if let Some(e) = failure {
            return Err(e);
        }
        written.map_err(|e| io_error(dest, e))?;
        self.written += extracted;
        tracing::info!(entry = %entry.name, "disk image extracted from {}", copy_name(zip));
        Ok(())
    }

    /// File given to `retro_load_game`: the only image, or a generated playlist. A user playlist whose kept
    /// `#` lines must reach the core, or a launch text, always gives a playlist.
    fn content(
        &mut self,
        game: &str,
        shape: Shape<'_>,
        ranges: &[Range<usize>],
    ) -> Result<PathBuf, RuntimeError> {
        match (shape.one, self.images.as_slice()) {
            (Some(index), images) => {
                check_chosen(shape.one, images.len())?;
                Ok(images[index].clone())
            }
            (None, [only]) if !self.needs_playlist(shape) => Ok(only.clone()),
            _ => {
                let (path, text) = self.playlist(game, shape, ranges)?;
                if !holds(&path, &text) {
                    let new = !exists(&path)?;
                    write_atomic_with(&path, FileMode::Default, |f| io::Write::write_all(f, &text))
                        .map_err(|e| io_error(&path, e))?;
                    if new {
                        self.made.push(path.clone());
                    }
                }
                Ok(path)
            }
        }
    }

    /// Same file as [`Self::content`] without writing anything: `None` when the playlist is not there as it should be.
    fn content_in_place(
        &mut self,
        game: &str,
        shape: Shape<'_>,
        ranges: &[Range<usize>],
    ) -> Result<Option<PathBuf>, RuntimeError> {
        if let Some(index) = shape.one {
            return Ok(self.images.get(index).cloned());
        }
        if !self.needs_playlist(shape) {
            return Ok(self.images.first().cloned());
        }
        let (path, text) = self.playlist(game, shape, ranges)?;
        Ok(holds(&path, &text).then_some(path))
    }

    fn needs_playlist(&self, shape: Shape<'_>) -> bool {
        self.images.len() != 1
            || shape.launch.is_some()
            || shape.layout.is_some_and(UserPlaylist::has_directives)
    }

    /// `<game>.m3u` next to the copies (relative names for the copies, absolute paths otherwise) or in the temp
    /// directory (absolute paths). `layout` (a user playlist) puts its kept `#` lines and labels back in place;
    /// `ranges[k]` are the images given by its `k`-th entry. `launch` (validated by [`validate_launch`]):
    /// `Command` ⇒ first line `#COMMAND:<launch>`; `Program` ⇒ first entry `<image>:<launch>`. Returns the path and
    /// the text.
    fn playlist(
        &mut self,
        game: &str,
        shape: Shape<'_>,
        ranges: &[Range<usize>],
    ) -> Result<(PathBuf, Vec<u8>), RuntimeError> {
        let Shape { layout, launch, .. } = shape;
        let dir = self.dest_dir()?;
        let path = dir.join(format!("{game}.m3u"));
        let mut text = Vec::new();
        let policy = self.policy;
        let mut program = match launch {
            Some((M3uLaunch::Command, command)) => {
                text.extend_from_slice(COMMAND_DIRECTIVE.as_bytes());
                text.extend_from_slice(command.as_bytes());
                text.push(b'\n');
                None
            }
            Some((M3uLaunch::Program, program)) => Some(program),
            Some((M3uLaunch::None, _)) | None => None,
        };
        let mut line = |text: &mut Vec<u8>,
                        image: &Path,
                        label: Option<&str>|
         -> Result<(), RuntimeError> {
            let entry = match policy {
                MediaPolicy::WorkingCopy => image.strip_prefix(&dir).unwrap_or(image),
                MediaPolicy::Direct => image,
            };
            let bytes = path_bytes(entry)?;
            if bytes.iter().any(|&b| b == b'\n' || b == b'\r' || b == b'|')
                || bytes.first() == Some(&b'#')
            {
                return Err(RuntimeError::InvalidMediaSet(format!(
                    "{} cannot be listed in a playlist",
                    file_name(image)
                )));
            }
            text.extend_from_slice(&bytes);
            if let Some(program) = program.take() {
                // `<path>:<program>` would be ambiguous (a Windows `C:\...` path under `Direct`).
                if bytes.contains(&b':') {
                    return Err(RuntimeError::InvalidLaunch(format!(
                        "{} contains `:`, so a program name cannot be appended to its playlist entry",
                        file_name(image)
                    )));
                }
                text.push(b':');
                text.extend_from_slice(program.as_bytes());
            }
            if let Some(label) = label {
                text.push(b'|');
                text.extend_from_slice(label.as_bytes());
            }
            text.push(b'\n');
            Ok(())
        };
        match layout {
            None => {
                for image in &self.images {
                    line(&mut text, image, None)?;
                }
            }
            Some(layout) => {
                let mut k = 0;
                for item in &layout.lines {
                    match item {
                        M3uLine::Directive(d) => {
                            text.extend_from_slice(d.as_bytes());
                            text.push(b'\n');
                        }
                        M3uLine::Entry { label, .. } => {
                            let range = ranges.get(k).cloned().unwrap_or_default();
                            k += 1;
                            // A label names one disk: a zip giving several loses it.
                            let label = label.as_deref().filter(|_| range.len() == 1);
                            for image in &self.images[range] {
                                line(&mut text, image, label)?;
                            }
                        }
                    }
                }
            }
        }
        Ok((path, text))
    }
}

fn holds(path: &Path, text: &[u8]) -> bool {
    read_bounded(path, text.len()).is_ok_and(|old| old == text)
}

fn file_size(path: &Path) -> Result<u64, RuntimeError> {
    fs::metadata(path)
        .map(|m| m.len())
        .map_err(|e| io_error(path, e))
}

fn copy_out(file: &Path, out: &mut dyn io::Write) -> Result<(), ArchiveError> {
    let mut input = fs::File::open(file).map_err(read_error)?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match input.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => out.write_all(&buf[..n]).map_err(write_error)?,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(read_error(e)),
        }
    }
}

/// Writes one entry of a `.7z`, and says what its content was.
fn write_7z_entry(dest: &Path, fill: &mut Fill<'_>) -> Result<SevenZipEntry, ArchiveError> {
    struct Summed<'f> {
        file: &'f mut fs::File,
        size: u64,
        crc: crc32fast::Hasher,
    }
    impl io::Write for Summed<'_> {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let n = self.file.write(data)?;
            self.crc.update(&data[..n]);
            self.size += n as u64;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }
    let mut failure = None;
    let mut entry = SevenZipEntry { size: 0, crc32: 0 };
    let written = write_atomic_with(dest, FileMode::Default, |file| {
        let mut out = Summed {
            file,
            size: 0,
            crc: crc32fast::Hasher::new(),
        };
        if let Err(e) = fill(&mut out) {
            failure = Some(e);
            return Err(io::Error::other("7z entry not extracted"));
        }
        entry = SevenZipEntry {
            size: out.size,
            crc32: out.crc.finalize(),
        };
        Ok(())
    });
    match failure {
        Some(e) => Err(e),
        None => written.map(|()| entry).map_err(write_error),
    }
}

/// Extension of `path` (empty when none or not UTF-8).
fn ext_of(path: &Path) -> &str {
    path.extension().and_then(|e| e.to_str()).unwrap_or("")
}

fn copy_too_large(source: &Path, size: u64, max: u64) -> RuntimeError {
    RuntimeError::InvalidMediaSet(format!(
        "{} is too large to be copied ({size} bytes, at most {max})",
        file_name(source)
    ))
}

/// An opened, untrusted zip archive.
pub(crate) type UserZip = ZipArchive<BufReader<fs::File>>;

/// An opened, untrusted archive of the user.
pub(crate) enum OpenArchive<'c> {
    Zip(UserZip),
    SevenZ(Box<SevenZ<'c>>),
    /// The only wanted file of a `.7z`, already taken out of it.
    Extracted(PathBuf),
}

impl OpenArchive<'_> {
    pub fn is_7z(&self) -> bool {
        !matches!(self, Self::Zip(_))
    }
}

/// Extension of the archives that are opened, `None` for any other file.
pub(crate) fn archive_kind(path: &Path) -> Option<&'static str> {
    ["zip", "7z"].into_iter().find(|kind| has_ext(path, kind))
}

/// Opens an archive as untrusted input and lists, without decoding anything, up to `max + 1` entries the core accepts
/// (`workcopy::archived_image_accepted`: never an archive nor a playlist; links and folders skipped); one more than
/// allowed, so that an oversized set is reported instead of silently losing disks. `None`: no such entry. One that names
/// other disks ([`PATH_LIST_EXTENSIONS`]) is left out; [`RuntimeError::InvalidMediaSet`] when there is nothing else.
///
/// `added`: rules of an added computer (design v8.6 §5.3), the same as `added_computer_files` of emu-library: the
/// disk chosen there is counted in this list.
pub(crate) fn archive_images<'c>(
    path: &Path,
    exts: &[String],
    limits: Limits,
    max: usize,
    added: Option<&AddedRules>,
    means: &Means<'c>,
) -> Result<Option<(OpenArchive<'c>, Vec<ArchiveEntry>)>, RuntimeError> {
    let path_list = RefCell::new(None);
    let accept = |whole: &[u8], name: &str| {
        if is_path_list(name) && workcopy::archived_image_accepted(exts, name) {
            path_list.replace(Some(name.to_owned()));
            return false;
        }
        workcopy::archived_image_accepted(exts, name)
            && added.is_none_or(|rules| {
                accepts_ext(&rules.extensions, ext_of(Path::new(name)))
                    && !content::is_mac_junk(whole)
            })
    };
    let max = max.saturating_add(1);
    // The disks of an added computer may come after any number of other files.
    let listed = if added.is_some() { usize::MAX } else { max };
    let (archive, mut entries) = if has_ext(path, "7z") {
        if is_dos(exts) {
            // One file out of a DOS game is not the game: whole or not at all.
            return if accepts_ext(exts, "7z") {
                Ok(None)
            } else {
                Err(RuntimeError::InvalidMediaSet(
                    "a .7z cannot be used as a disk of a DOS game".into(),
                ))
            };
        }
        let _held = means.hold_gate().map_err(|e| extraction_error(path, e))?;
        let archive = SevenZ::open(path, means.cancel).map_err(|e| extraction_error(path, e))?;
        let entries = archive.accepted_by(accept, listed);
        (OpenArchive::SevenZ(Box::new(archive)), entries)
    } else {
        let mut archive = content::open_archive(path, limits)?;
        let entries = content::accepted_entries_by(&mut archive, path, accept, listed)?;
        (OpenArchive::Zip(archive), entries)
    };
    if added.is_some() {
        entries.retain(|e| e.declared > 0);
    }
    if entries.is_empty() {
        // Whole, the core would open that file.
        return match path_list.into_inner() {
            Some(name) => Err(names_other_disks(path, &name)),
            None => Ok(None),
        };
    }
    // Logical disk order, whatever the order of the archive (a `.m3u` lists them as extracted).
    let Some(rules) = added else {
        crate::diskorder::sort_zip_disks(&mut entries);
        return Ok(Some((archive, entries)));
    };
    let is_disk = |e: &ArchiveEntry| accepts_ext(&rules.disk_images, ext_of(Path::new(&e.name)));
    if entries.iter().any(is_disk) {
        entries.retain(is_disk);
        crate::diskorder::sort_disks(&mut entries);
        entries.truncate(max);
    } else {
        entries.truncate(1);
    }
    Ok(Some((archive, entries)))
}

fn exists(path: &Path) -> Result<bool, RuntimeError> {
    // `symlink_metadata`: a dangling link still counts as present (never written through).
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_error(path, e)),
    }
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Result<Vec<u8>, RuntimeError> {
    use std::os::unix::ffi::OsStrExt;
    Ok(path.as_os_str().as_bytes().to_vec())
}

#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Result<Vec<u8>, RuntimeError> {
    // libretro reads playlists as UTF-8 on Windows.
    path.to_str()
        .map(|s| s.as_bytes().to_vec())
        .ok_or_else(|| RuntimeError::InvalidMediaSet(format!("non UTF-8 path {}", file_name(path))))
}

/// Streams `source` into `dest` atomically; `source` is only read. Returns the bytes copied.
fn copy_file(
    source: &Path,
    dest: &Path,
    max: u64,
    cancel: &AtomicBool,
) -> Result<u64, RuntimeError> {
    let mut input = fs::File::open(source).map_err(|e| io_error(source, e))?;
    let meta = input.metadata().map_err(|e| io_error(source, e))?;
    if !meta.is_file() {
        return Err(RuntimeError::InvalidMediaSet(format!(
            "{} is not a file",
            file_name(source)
        )));
    }
    if meta.len() > max {
        return Err(RuntimeError::ContentTooLarge {
            path: source.to_path_buf(),
            size: meta.len(),
        });
    }
    let mut read_error = None;
    let mut grown = None;
    let mut copied = 0;
    let written = write_atomic_with(dest, FileMode::Default, |out| {
        // The file may grow after `metadata`: one byte past the limit detects it.
        let mut limited = (&mut input).take(max + 1);
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            if is_cancelled(cancel) {
                return Err(io::Error::other("canceled"));
            }
            let n = match limited.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    let kind = e.kind();
                    read_error = Some(e);
                    return Err(io::Error::new(kind, "source not readable"));
                }
            };
            io::Write::write_all(out, &buf[..n])?;
            total += n as u64;
        }
        if total > max {
            grown = Some(total);
            return Err(io::Error::other("source too large"));
        }
        copied = total;
        Ok(())
    });
    if let Some(e) = read_error {
        return Err(io_error(source, e));
    }
    if let Some(size) = grown {
        return Err(RuntimeError::ContentTooLarge {
            path: source.to_path_buf(),
            size,
        });
    }
    if written.is_err() && is_cancelled(cancel) {
        return Err(extraction_error(source, ArchiveError::Cancelled));
    }
    written.map_err(|e| io_error(dest, e))?;
    Ok(copied)
}

/// `#` lines of a user `.m3u` copied into a generated one (design v3.0 §3.5.1, white list): `#SAVEDISK:` (puae:
/// an empty save disk created by the core, named after the playlist) and `#LABEL:`. [`COMMAND_DIRECTIVE`] is
/// kept only for `M3uLaunch::Command` (cap32 types it into the machine), never for cores that read it as
/// arguments (VICE) or ignore it.
const KEPT_DIRECTIVES: [&str; 2] = ["#SAVEDISK:", "#LABEL:"];

/// Launch command of cap32 (`M3uLaunch::Command`).
const COMMAND_DIRECTIVE: &str = "#COMMAND:";

/// Usual first line of an `.m3u`: dropped without being counted in `PreparedMedia::dropped_lines`.
const EXTM3U_HEADER: &str = "#EXTM3U";

/// Longest launch text (`MediaSet::launch`, `#COMMAND:` of a user `.m3u`).
const MAX_LAUNCH_CHARS: usize = 64;

/// `MediaSet::launch` checked against `mode` (design v5.0 §3.2): `None` when absent or blank; otherwise printable
/// ASCII (no line break), at most 64 characters, and without `:` `|` `#` for `Program` (they would change the
/// meaning of the entry). Any text with `M3uLaunch::None` is refused.
fn validate_launch(launch: Option<&str>, mode: M3uLaunch) -> Result<Option<&str>, RuntimeError> {
    let Some(text) = launch.filter(|t| !t.trim().is_empty()) else {
        return Ok(None);
    };
    let refuse = |why: &str| Err(RuntimeError::InvalidLaunch(why.to_owned()));
    if mode == M3uLaunch::None {
        return refuse("this core takes no launch command");
    }
    if !text.chars().all(|c| matches!(c, ' '..='~')) {
        return refuse("only printable ASCII characters, on one line");
    }
    if text.len() > MAX_LAUNCH_CHARS {
        return refuse("at most 64 characters");
    }
    if mode == M3uLaunch::Program && text.contains([':', '|', '#']) {
        return refuse("a program name cannot contain `:`, `|` or `#`");
    }
    Ok(Some(text))
}

/// Text files that name disks by their paths (`cmd`: VICE, px68k, np2kai; `vfl`: VICE; `yaml`: AppleWin; `rvvm`: RVVM).
/// The core would open the originals, even from a copy of the file. Same list as the added machines of emu-library.
const PATH_LIST_EXTENSIONS: [&str; 4] = ["cmd", "vfl", "yaml", "rvvm"];

/// Whether a file name is one of [`PATH_LIST_EXTENSIONS`], also as `<image>:<program>` (VICE).
fn is_path_list(name: &str) -> bool {
    let image = name.split(':').next().unwrap_or(name);
    [name, image].iter().any(|name| {
        // Windows ignores a final dot or space.
        let name = name.trim_end_matches(['.', ' ']);
        PATH_LIST_EXTENSIONS
            .iter()
            .any(|x| has_ext(Path::new(name), x))
    })
}

fn names_other_disks(list: &Path, name: &str) -> RuntimeError {
    RuntimeError::InvalidMediaSet(format!(
        "{}: `{name}` names other disks instead of being one",
        file_name(list)
    ))
}

/// Refuses the files of [`PATH_LIST_EXTENSIONS`] given as disks.
fn check_no_path_list_in(images: &[PathBuf]) -> Result<(), RuntimeError> {
    match images
        .iter()
        .map(|i| file_name(i))
        .find(|n| is_path_list(n))
    {
        Some(name) => Err(RuntimeError::InvalidMediaSet(format!(
            "`{name}` names other disks instead of being one"
        ))),
        None => Ok(()),
    }
}

/// Refuses a user playlist with a line of [`PATH_LIST_EXTENSIONS`].
fn check_no_path_list(playlist: &Path, text: &str) -> Result<(), RuntimeError> {
    for line in text.split(['\n', '\r']) {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.starts_with('#') {
            continue;
        }
        let entry = playlist_entry_path(line.split('|').next().unwrap_or(line).trim());
        let name = file_name(&entry);
        if is_path_list(&name) {
            return Err(names_other_disks(playlist, &name));
        }
    }
    Ok(())
}

/// Longest `#` line or `|label` kept from a user playlist (longer ones are dropped, not cut).
const MAX_KEPT_LINE_BYTES: usize = 256;

/// A user `.m3u`, as kept to produce a working one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UserPlaylist {
    pub lines: Vec<M3uLine>,
    /// `#` lines left out by the white list (`#EXTM3U` and a `#COMMAND:` replaced by `MediaSet::launch` excepted).
    pub dropped: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum M3uLine {
    /// Resolved path of an entry, with its `|label` when it is safe to repeat.
    Entry {
        path: PathBuf,
        label: Option<String>,
    },
    /// A white-listed `#` line, verbatim (trimmed).
    Directive(String),
}

impl UserPlaylist {
    fn entries(&self) -> Vec<PathBuf> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                M3uLine::Entry { path, .. } => Some(path.clone()),
                M3uLine::Directive(_) => None,
            })
            .collect()
    }

    fn has_directives(&self) -> bool {
        self.lines
            .iter()
            .any(|l| matches!(l, M3uLine::Directive(_)))
    }
}

/// Text kept from a user playlist (`#` line or label): no control character, bounded length.
fn keepable(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_KEPT_LINE_BYTES && !text.chars().any(char::is_control)
}

/// Entries of a user `.m3u` (see [`read_playlist`]).
pub(crate) fn parse_playlist(playlist: &Path) -> Result<Vec<PathBuf>, RuntimeError> {
    read_playlist(playlist).map(|p| p.entries())
}

/// [`read_playlist_for`] for a core without `m3u_launch`.
pub(crate) fn read_playlist(playlist: &Path) -> Result<UserPlaylist, RuntimeError> {
    read_playlist_for(playlist, M3uLaunch::None, false)
}

/// A user `.m3u` (≤ 64 KiB, ≤ [`MAX_MEDIA_IMAGES`] entries): blank lines skipped, `#` lines kept only when
/// white-listed ([`KEPT_DIRECTIVES`]), a `|label` suffix kept apart, paths absolute or relative to the playlist's
/// folder; `..`, and drive or root prefixes on a relative path, are refused, as are non-UTF-8 files and control
/// characters inside an entry, and entries that name other disks ([`PATH_LIST_EXTENSIONS`]). Backslashes are separators
/// on every platform (playlists made on Windows).
///
/// `#COMMAND:` (design v5.0 §3.2): kept at its place only with `M3uLaunch::Command`, when no launch text
/// replaces it (`has_launch`) and its command passes [`validate_launch`] (first one only); dropped otherwise.
pub(crate) fn read_playlist_for(
    playlist: &Path,
    mode: M3uLaunch,
    has_launch: bool,
) -> Result<UserPlaylist, RuntimeError> {
    let bytes = read_bounded(playlist, MAX_PLAYLIST_BYTES).map_err(|e| io_error(playlist, e))?;
    if bytes.len() > MAX_PLAYLIST_BYTES {
        return Err(RuntimeError::InvalidMediaSet(format!(
            "{} is larger than {MAX_PLAYLIST_BYTES} bytes",
            file_name(playlist)
        )));
    }
    let base = playlist.parent().unwrap_or(Path::new(""));
    let text = std::str::from_utf8(&bytes).map_err(|_| {
        RuntimeError::InvalidMediaSet(format!("{} is not UTF-8", file_name(playlist)))
    })?;
    check_no_path_list(playlist, text)?;
    let mut lines = Vec::new();
    let mut count = 0;
    let mut dropped = 0u32;
    let mut has_command = false;
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            if let Some(command) = line.strip_prefix(COMMAND_DIRECTIVE)
                && mode == M3uLaunch::Command
            {
                if has_launch {
                    // Replaced by the launch text of the game, written first.
                    continue;
                }
                match validate_launch(Some(command), mode) {
                    Ok(Some(_)) if !has_command => {
                        has_command = true;
                        lines.push(M3uLine::Directive(line.to_owned()));
                    }
                    Ok(_) => dropped += 1,
                    Err(e) => {
                        tracing::warn!("{}: `#COMMAND:` dropped ({e})", playlist.display());
                        dropped += 1;
                    }
                }
                continue;
            }
            let kept = KEPT_DIRECTIVES.iter().any(|d| line.starts_with(d));
            if kept && keepable(line) {
                lines.push(M3uLine::Directive(line.to_owned()));
            } else if kept {
                tracing::warn!(
                    "{}: `#` line dropped (too long or control characters)",
                    playlist.display()
                );
                dropped += 1;
            } else if !line.eq_ignore_ascii_case(EXTM3U_HEADER) {
                dropped += 1;
            }
            continue;
        }
        let (entry, label) = match line.split_once('|') {
            Some((entry, label)) => (entry.trim(), Some(label.trim())),
            None => (line, None),
        };
        if entry.is_empty() {
            continue;
        }
        if entry.chars().any(char::is_control) {
            return Err(RuntimeError::InvalidMediaSet(format!(
                "{}: an entry contains a control character",
                file_name(playlist)
            )));
        }
        let entry = playlist_entry_path(entry);
        let refuse = |why: &str| {
            RuntimeError::InvalidMediaSet(format!(
                "{}: entry `{}` {why}",
                file_name(playlist),
                file_name(&entry)
            ))
        };
        if entry.components().any(|c| c == Component::ParentDir) {
            return Err(refuse("goes up with `..`"));
        }
        let path = if entry.is_absolute() {
            entry
        } else {
            if entry
                .components()
                .any(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
            {
                return Err(refuse("has a drive or root prefix"));
            }
            base.join(entry)
        };
        if count >= MAX_MEDIA_IMAGES {
            return Err(too_many());
        }
        count += 1;
        let label = label.filter(|l| keepable(l)).map(str::to_owned);
        lines.push(M3uLine::Entry { path, label });
    }
    if count == 0 {
        return Err(RuntimeError::InvalidMediaSet(format!(
            "{} lists no disk",
            file_name(playlist)
        )));
    }
    Ok(UserPlaylist { lines, dropped })
}

fn playlist_entry_path(entry: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(entry)
    } else {
        PathBuf::from(entry.replace('\\', "/"))
    }
}

/// Deletes the save files a core wrote next to its saves for one game (`game_saves` of `cores.toml`, design
/// v3.0 §3.5.3; puae: `{game}.save*.adf` created for `#SAVEDISK:`), and returns the deleted paths. The core must
/// not be running that game.
///
/// `patterns` are file names, optionally preceded by at most two literal folders (`opera/per_game/{game}.*.srm`,
/// folders `[a-z0-9_]+` walked without following links): `{game}` stands for `content_name` (the content name handed to
/// the core), at most one `*` matches any run of characters other than `.` (so that the files of a game whose
/// name extends this one, `X.saveY` for `X`, are never matched). A pattern holding a backslash, `..`, a folder that is not
/// a plain literal, more than two folders, or more than one `*` is refused (`InvalidMediaSet`), nothing is
/// deleted. Only regular files directly inside `saves_core_dir` or one of the literal sub-folders of a pattern
/// are looked at (never a recursive walk, links never followed).
///
/// Known limit: a file is checked (`symlink_metadata`) then removed later, so a local process could swap it for
/// a link in between; `remove_file` removes a link itself, never its target, and this is not a privilege
/// boundary (same user).
pub fn reset_core_game_files(
    saves_core_dir: &Path,
    content_name: &str,
    patterns: &[String],
) -> Result<Vec<PathBuf>, RuntimeError> {
    let invalid = |why: String| RuntimeError::InvalidMediaSet(why);
    if content_name.is_empty()
        || content_name == "."
        || content_name == ".."
        || content_name.contains(['/', '\\', '\0'])
    {
        return Err(invalid(format!("`{content_name}` is not a content name")));
    }
    let globs = patterns
        .iter()
        .map(|p| {
            SaveGlob::new(p, content_name)
                .ok_or_else(|| invalid(format!("invalid save pattern `{p}`")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if globs.is_empty() {
        return Ok(Vec::new());
    }
    let mut doomed = Vec::new();
    for glob in &globs {
        // Folders are walked one component at a time, never through a link: a link or a file in the path
        // means nothing is deleted for this pattern.
        let mut folder = saves_core_dir.to_path_buf();
        let mut reachable = true;
        for part in &glob.dirs {
            folder.push(part);
            match fs::symlink_metadata(&folder) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => {
                    tracing::warn!(
                        "{} is not a plain folder: save pattern skipped",
                        folder.display()
                    );
                    reachable = false;
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    reachable = false;
                    break;
                }
                Err(e) => return Err(io_error(&folder, e)),
            }
        }
        if !reachable {
            continue;
        }
        let dir = match fs::read_dir(&folder) {
            Ok(dir) => dir,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(io_error(&folder, e)),
        };
        for entry in dir {
            let entry = entry.map_err(|e| io_error(&folder, e))?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !glob.matches(&name) {
                continue;
            }
            let path = entry.path();
            // `symlink_metadata`: a link (or a folder) matching the pattern is not a file the core wrote.
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_file() => doomed.push(path),
                Ok(_) => tracing::warn!(
                    "{} matches a save pattern but is not a file: kept",
                    path.display()
                ),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(io_error(&path, e)),
            }
        }
    }
    doomed.sort();
    doomed.dedup();
    let mut removed = Vec::with_capacity(doomed.len());
    for path in doomed {
        match fs::remove_file(&path) {
            Ok(()) => {
                tracing::info!("core save file removed: {}", path.display());
                removed.push(path);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_error(&path, e)),
        }
    }
    Ok(removed)
}

/// One `game_saves` pattern with `{game}` substituted: a literal file name, or `prefix*suffix`.
#[derive(Debug)]
struct SaveGlob {
    /// Literal folders (at most two, `[a-z0-9_]+`) below the core's save folder.
    dirs: Vec<String>,
    prefix: String,
    /// `None`: no `*`, the whole name is `prefix`.
    suffix: Option<String>,
}

impl SaveGlob {
    /// `None` for anything but a file name: separators, `..`, NUL, more than one `*`, or no `{game}` (a pattern
    /// that does not name the game would reach the files of every game).
    fn new(full_pattern: &str, game: &str) -> Option<Self> {
        let mut pieces: Vec<&str> = full_pattern.split('/').collect();
        let pattern = pieces.pop()?;
        if pieces.len() > 2
            || !pieces.iter().all(|d| {
                !d.is_empty()
                    && d.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            })
        {
            return None;
        }
        let dirs = pieces.into_iter().map(str::to_owned).collect();
        if pattern.is_empty()
            || pattern.contains(['/', '\\', '\0', ':'])
            || pattern == "."
            || pattern == ".."
            || pattern.matches('*').count() > 1
            || !pattern.contains("{game}")
        {
            return None;
        }
        // Split before substituting: a `*` inside the game name is a literal character.
        let (prefix, suffix) = match pattern.split_once('*') {
            Some((p, s)) => (p, Some(s)),
            None => (pattern, None),
        };
        let prefix = prefix.replace("{game}", game);
        let suffix = suffix.map(|s| s.replace("{game}", game));
        let literal = prefix.clone() + suffix.as_deref().unwrap_or("");
        if literal.is_empty() || literal == "." || literal == ".." {
            return None;
        }
        Some(Self {
            dirs,
            prefix,
            suffix,
        })
    }

    fn matches(&self, name: &str) -> bool {
        match &self.suffix {
            None => name == self.prefix,
            Some(suffix) => {
                name.len() >= self.prefix.len() + suffix.len()
                    && name.starts_with(&self.prefix)
                    && name.ends_with(suffix.as_str())
                    // The `*` never absorbs a `.`: `X.saveY.save1.adf` (game `X.saveY`) is not a file of
                    // game `X` for `{game}.save*.adf`. Cores number their saves, they do not add dots.
                    && !name[self.prefix.len()..name.len() - suffix.len()].contains('.')
            }
        }
    }
}

/// Removes a file or a link without following it.
fn remove_link(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        // Windows: a directory symlink or a junction is a directory entry; `RemoveDirectoryW` deletes the link
        // itself, not the target's content.
        Err(e) if cfg!(windows) => fs::remove_dir(path).map_err(|_| e),
        other => other,
    }
}

/// One entry of the disk menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskSlot {
    pub index: u32,
    /// Core label, else file name, else `Disk <n>`.
    pub label: String,
    pub path: Option<PathBuf>,
}

/// Disk swapping for the running game, borrowed from [`Emulator::disks`]. Sequencing (eject → select →
/// insert) is done here so that the UI only says what it wants. Errors of the core are returned as
/// `RuntimeError::Libretro`.
pub struct Disks<'a> {
    pub(crate) emulator: &'a mut Emulator,
}

impl Disks<'_> {
    fn control(&mut self) -> Result<DiskControl<'_>, RuntimeError> {
        self.emulator
            .core
            .disk_control()
            .ok_or(RuntimeError::NoDiskControl)
    }

    pub fn kind(&mut self) -> DiskControlKind {
        self.control().map_or(DiskControlKind::Basic, |c| c.kind())
    }

    pub fn slots(&mut self) -> Vec<DiskSlot> {
        let known: Vec<PathBuf> = self
            .emulator
            .prepared
            .as_ref()
            .map(|p| p.images.clone())
            .unwrap_or_default();
        let Ok(mut control) = self.control() else {
            return Vec::new();
        };
        // The count comes from the core: never trust it to size a menu.
        let num = control.num_images().min(MAX_MEDIA_IMAGES as u32);
        let slots: Vec<DiskSlot> = (0..num)
            .map(|index| {
                // The basic interface has no paths: the prepared list is in the same order.
                let path = control
                    .image_path(index)
                    .or_else(|| known.get(index as usize).cloned());
                let label = control
                    .image_label(index)
                    .or_else(|| {
                        path.as_deref()
                            .and_then(Path::file_stem)
                            .map(|s| s.to_string_lossy().into_owned())
                    })
                    .unwrap_or_else(|| format!("Disk {}", index + 1));
                DiskSlot { index, label, path }
            })
            .collect();
        slots
            .into_iter()
            .filter(|s| !s.path.as_ref().is_some_and(|p| self.is_deleted(p)))
            .collect()
    }

    /// `None` when the drive is empty or ejected. The drive that the menu changes, for a core with two.
    pub fn current(&mut self) -> Option<u32> {
        if let Some(drives) = self.drives() {
            let disk = drives.active()?.to_path_buf();
            return self.index_of_path(&disk);
        }
        let mut control = self.control().ok()?;
        if control.is_ejected() {
            return None;
        }
        let index = control.image_index();
        (index < control.num_images()).then_some(index)
    }

    /// Ejects, selects `index`, inserts. On a refusal of the core the previous disk is put back when possible. The disk of
    /// [`Self::other_drive`] is refused.
    pub fn insert(&mut self, index: u32) -> Result<(), RuntimeError> {
        let drives = self.drives();
        let mut control = self.control()?;
        let num = control.num_images();
        if index >= num {
            return Err(RuntimeError::InvalidMediaSet(format!(
                "no disk {} (the core has {num})",
                index + 1
            )));
        }
        if let Some(drives) = drives {
            self.insert_in_drive(index, &drives)?;
            tracing::info!(index, "disk inserted");
            return Ok(());
        }
        let was_ejected = control.is_ejected();
        let previous = control.image_index();
        if !was_ejected {
            control.set_ejected(true)?;
        }
        if let Err(e) = control.set_image_index(index) {
            if !was_ejected && let Err(restore) = control.set_ejected(false) {
                tracing::warn!("previous disk not reinserted: {restore}");
            }
            return Err(e.into());
        }
        if let Err(e) = control.set_ejected(false) {
            // Back to the previous disk, in the previous tray state.
            if control.set_image_index(previous).is_ok() && !was_ejected {
                let _ = control.set_ejected(false);
            }
            return Err(e.into());
        }
        tracing::info!(index, "disk inserted");
        Ok(())
    }

    /// Next image (wraps); the usual « changer de disquette » action. Returns the inserted index. Never the disk of
    /// [`Self::other_drive`].
    pub fn insert_next(&mut self) -> Result<u32, RuntimeError> {
        let num = self.control()?.num_images().min(MAX_MEDIA_IMAGES as u32);
        if num == 0 {
            return Err(RuntimeError::InvalidMediaSet("no disk image".into()));
        }
        if let Some(drives) = self.drives() {
            return self.next_in_drive(&drives);
        }
        let next = self.current().map_or(0, |current| (current + 1) % num);
        self.insert(next)?;
        Ok(next)
    }

    pub fn eject(&mut self) -> Result<(), RuntimeError> {
        if let Some(drives) = self.drives() {
            return self.eject_drive(&drives);
        }
        self.control()?.set_ejected(true)?;
        Ok(())
    }

    /// Adds an image during the session and returns its index; it is not inserted. Under `WorkingCopy` (and for
    /// `File` / `NoGame` sessions, whose policy is unknown) the core gets a working copy in
    /// the game's working-copy folder ([`PreparedMedia::work_dir`], else `<saves>/<core_id>/<game>.disks/`): the
    /// copy made the last time the same source was added is reused (with its progress), otherwise a new copy is
    /// made under a free name (never merged with a file of another source); an archive the core cannot read
    /// gives its first accepted entry. A `.7z` is extracted here, on the calling thread; if another one is still being
    /// decoded after 2 s, [`ArchiveError::Busy`] and the list is unchanged. The generated playlist is unchanged; a working copy is recorded in the
    /// folder's manifest and re-added at the next sessions (`EmulatorOptions::restore_added_disks`). At most
    /// [`MAX_MEDIA_IMAGES`] images: beyond, the addition is refused (nothing is forgotten to make room).
    pub fn add(&mut self, image: &Path) -> Result<u32, RuntimeError> {
        let num = self.control()?.num_images();
        if num as usize >= MAX_MEDIA_IMAGES {
            return Err(list_full());
        }
        let path = self.emulator.stage_added_image(image)?;
        self.append(&path)
    }

    /// Appends `path` to the core's list (`add_image` + `replace_image`, tray state kept, not inserted) and to the
    /// prepared list; returns its index. Shared by [`Self::add`] and the restoration of added disks.
    pub(crate) fn append(&mut self, path: &Path) -> Result<u32, RuntimeError> {
        let given = for_core(&self.emulator.core_id, path).into_owned();
        // Looked at before the list changes. Such a core adds an image without moving the disks.
        let two_drives = self.drives().is_some();
        let mut control = self.control()?;
        let num = control.num_images();
        if num as usize >= MAX_MEDIA_IMAGES {
            return Err(list_full());
        }
        let was_ejected = two_drives || control.is_ejected();
        if !was_ejected {
            control.set_ejected(true)?;
        }
        let added = control
            .add_image()
            .map_err(RuntimeError::from)
            .and_then(|()| {
                control.replace_image(num, Some(&given)).map_err(|e| {
                    // Drop the empty slot left by `add_image`.
                    let _ = control.replace_image(num, None);
                    RuntimeError::from(e)
                })
            });
        let reinserted = if was_ejected {
            Ok(())
        } else {
            control.set_ejected(false)
        };
        added?;
        reinserted?;
        self.note_back(path);
        self.emulator.note_added_copy(path);
        if let Some(prepared) = self.emulator.prepared.as_mut() {
            prepared.images.push(path.to_path_buf());
        }
        tracing::info!(index = num, "disk {} added", copy_name(path));
        Ok(num)
    }
}

/// The core's list is full: the player must remove an added disk first (the UI says « retirez une disquette
/// ajoutée »).
pub(crate) fn list_full() -> RuntimeError {
    RuntimeError::DiskListFull {
        max: MAX_MEDIA_IMAGES,
    }
}

impl Emulator {
    /// The core now knows `path`: a session without copies of its own may have got its first one.
    fn note_added_copy(&mut self, path: &Path) {
        let prepared = self.prepared.as_ref().and_then(|p| p.work_dir.as_ref());
        let saves_core_dir = self.save_root.join(&self.core_id);
        if prepared.is_none()
            && self.work_note.is_none()
            && let Some(dir) = path.parent()
            && dir.parent() == Some(saves_core_dir.as_path())
        {
            self.work_note = WorkNote::of(dir);
        }
    }

    /// Copy / extraction of an image added from the disk menu, as `prepare_media` would do it.
    fn stage_added_image(&mut self, image: &Path) -> Result<PathBuf, RuntimeError> {
        let over_limit = Cell::new(None);
        let path = self
            .stage_added_image_inner(image, &over_limit)
            .map_err(disk_full)?;
        self.cache_over_limit = over_limit.get().or(self.cache_over_limit);
        Ok(path)
    }

    fn stage_added_image_inner(
        &mut self,
        image: &Path,
        over_limit: &Cell<Option<u64>>,
    ) -> Result<PathBuf, RuntimeError> {
        check_no_path_list_in(&[image.to_path_buf()])?;
        let rules = self
            .media_rules
            .clone()
            .unwrap_or_else(|| MediaRules::new(MediaPolicy::WorkingCopy));
        let exts = self.core.system_info().valid_extensions.clone();
        let gate = Arc::clone(&self.decode_gate);
        let temp_root = crate::content_dir::system_temp_dir();
        let (save_dir, state_dir) = (self.save_root.clone(), self.state_root.clone());
        let cache_dir = self.cache_root.clone();
        let means = Means {
            room: Some(Room {
                save_dir: &save_dir,
                cache_dir: &cache_dir,
                state_dir: &state_dir,
                bytes: self.archive_cache_bytes,
            }),
            over_limit: Some(over_limit),
            ..Means::direct(&temp_root, &gate)
        };
        let copied = rules.policy == MediaPolicy::WorkingCopy && !rules.is_direct(image);
        let unprotected = self.prepared.as_ref().is_some_and(|p| p.unprotected);
        let check_space = rules.added.is_some() || self.private_content;
        if copied && !unprotected {
            let known = self
                .prepared
                .as_ref()
                .map(|p| p.images.as_slice())
                .unwrap_or_default();
            let prepared_dir = self.prepared.as_ref().and_then(|p| p.work_dir.clone());
            let saves_core_dir = self.save_root.join(&self.core_id);
            let game = game_name_from_str(&self.game_name);
            let added = copies::Added {
                image,
                rules: &rules,
                exts: &exts,
                limits: self.limits,
                known,
                means: &means,
                check_space,
            };
            return match prepared_dir {
                // The session holds the lock.
                Some(dir) => added.copy_to(&dir),
                None => {
                    if self.work_note.is_none() {
                        recover_alone(
                            &saves_core_dir,
                            &game,
                            &work_dir_for(&saves_core_dir, &game),
                        )?;
                    }
                    added.copy_alone(&saves_core_dir, &game, &mut self.copy_locks)
                }
            };
        }
        let policy = if copied {
            MediaPolicy::WorkingCopy
        } else {
            MediaPolicy::Direct
        };
        let mut stage = Stage::new(policy, &rules, &exts, self.limits, &means);
        stage.temp_dir = self.prepared.as_ref().and_then(|p| p.temp_dir.clone());
        // Names already handed to the core keep theirs; a new name never overwrites them in the temp directory.
        stage.fresh = true;
        for known in self.prepared.iter().flat_map(|p| &p.images) {
            if let Some(name) = known.file_name() {
                stage.used.insert(name.to_string_lossy().to_lowercase());
            }
        }
        if copied {
            // Unprotected session: beside its other copies.
            if let Some(temp) = &stage.temp_dir {
                stage.work_dir = temp.path().to_path_buf();
            }
            let image = [image.to_path_buf()];
            let (max, added) = (stage.max_copy, rules.added.as_ref());
            let mut plan = Plan::new(&image, &exts, self.limits, 1, max, added, &means)?;
            stage.allocate(0, &image[0], plan.items[0].entry.as_ref())?;
            if check_space {
                crate::free_space::check(&stage.work_dir, stage.reserved)?;
            }
            stage.run(&mut plan.archives)?;
        } else {
            let mut archives = Vec::new();
            stage.add_source(image, 1, &mut archives)?;
            stage.run(&mut archives)?;
        }
        let path = stage
            .images
            .pop()
            .ok_or_else(|| RuntimeError::NoContentInArchive(image.to_path_buf()))?;
        if let (Some(prepared), Some(temp)) = (self.prepared.as_mut(), stage.temp_dir) {
            prepared.temp_dir.get_or_insert(temp);
        }
        Ok(path)
    }
}

#[cfg(test)]
mod launch_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::tests::build_zip;
    use crate::workcopy::{DirState, MANIFEST_NAME, Manifest, Origin};
    use tempfile::TempDir;

    fn exts() -> Vec<String> {
        ["st", "msa", "m3u"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }

    struct Fixture {
        tmp: TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            let f = Self {
                tmp: tempfile::tempdir().unwrap(),
            };
            fs::create_dir_all(f.roms()).unwrap();
            fs::create_dir_all(f.saves()).unwrap();
            f
        }
        fn roms(&self) -> PathBuf {
            self.tmp.path().join("roms")
        }
        fn saves(&self) -> PathBuf {
            self.tmp.path().join("saves/hatari")
        }
        fn file(&self, rel: &str, data: &[u8]) -> PathBuf {
            // Component-wise join: a `/` inside `rel` must not leave a mixed-separator path on Windows.
            let path = rel.split('/').fold(self.roms(), |p, c| p.join(c));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, data).unwrap();
            path
        }
        fn prepare(
            &self,
            set: &MediaSet,
            policy: MediaPolicy,
        ) -> Result<PreparedMedia, RuntimeError> {
            prepare_media(set, &MediaRules::new(policy), &exts(), &self.saves())
        }
        /// Every file under the temp root except `roms/` and the locks (never deleted), relative.
        fn written(&self) -> Vec<String> {
            fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
                for e in fs::read_dir(dir).unwrap() {
                    let p = e.unwrap().path();
                    if p.is_dir() {
                        walk(&p, root, out);
                    } else if !p.to_string_lossy().ends_with(".disks.lock") {
                        out.push(
                            p.strip_prefix(root)
                                .unwrap()
                                .to_string_lossy()
                                .replace('\\', "/"),
                        );
                    }
                }
            }
            let mut out = Vec::new();
            walk(&self.saves(), self.tmp.path(), &mut out);
            out.sort();
            out
        }
    }

    fn set(name: &str, images: Vec<PathBuf>) -> MediaSet {
        MediaSet {
            name: name.into(),
            images,
            playlist: None,
            launch: None,
        }
    }

    thread_local! {
        /// Outlives the content folders held by the results of `with_means`; removed with the test thread.
        static TEMP_ROOT: TempDir = tempfile::tempdir().unwrap();
    }

    fn with_means<T>(f: impl FnOnce(&Means<'_>) -> T) -> T {
        TEMP_ROOT.with(|tmp| f(&Means::direct(tmp.path(), &Mutex::new(()))))
    }

    /// `prepare_media` with other limits.
    fn prepare_limited(
        set: &MediaSet,
        rules: &MediaRules,
        exts: &[String],
        saves: &Path,
        limits: Limits,
    ) -> Result<PreparedMedia, RuntimeError> {
        with_means(|means| prepare_media_with(set, rules, exts, saves, limits, means))
            .map(|(media, _)| media)
    }

    fn add_copy(dir: &Path, image: &Path, known: &[PathBuf]) -> Result<PathBuf, RuntimeError> {
        with_means(|means| {
            copies::Added {
                image,
                rules: &MediaRules::new(MediaPolicy::WorkingCopy),
                exts: &exts(),
                limits: Limits::DEFAULT,
                known,
                means,
                check_space: false,
            }
            .copy_to(dir)
        })
    }

    fn snapshot(paths: &[PathBuf]) -> Vec<Vec<u8>> {
        paths.iter().map(|p| fs::read(p).unwrap()).collect()
    }

    #[test]
    fn added_disk_never_reuses_another_sources_copy() {
        let f = Fixture::new();
        let own = f.file("Game/Disk 1.st", b"own");
        let other = f.file("Other/Disk 1.st", b"other");
        let p = f
            .prepare(&set("Game", vec![own]), MediaPolicy::WorkingCopy)
            .unwrap();
        fs::write(&p.images[0], b"progress").unwrap();
        let emu_stage = |prepared: &PreparedMedia, src: &Path| {
            let work = prepared.work_dir.clone().unwrap();
            add_copy(&work, src, &prepared.images).unwrap()
        };
        let added = emu_stage(&p, &other);
        assert_ne!(added, p.images[0]);
        assert_eq!(fs::read(&added).unwrap(), b"other");
        assert_eq!(fs::read(&p.images[0]).unwrap(), b"progress");
        // Next session: the name is taken on disk, so a third source cannot adopt it either.
        let third = f.file("Third/Disk 1.st", b"third");
        let again = emu_stage(&p, &third);
        assert_ne!(again, added);
        assert_eq!(fs::read(&again).unwrap(), b"third");
        assert_eq!(fs::read(&added).unwrap(), b"other");
    }

    #[test]
    fn working_copy_single_is_created_once_and_reused() {
        let f = Fixture::new();
        let d1 = f.file("Game.st", b"original");
        let s = set("Game", vec![d1.clone()]);
        let p = f.prepare(&s, MediaPolicy::WorkingCopy).unwrap();
        let work = f.saves().join("Game.disks");
        assert_eq!(p.work_dir.as_deref(), Some(work.as_path()));
        assert_eq!(p.content, work.join("Game.st"));
        assert_eq!(p.images, [work.join("Game.st")]);
        // The core writes into the copy; the next launch keeps that progress.
        fs::write(&p.content, b"progress").unwrap();
        let again = f.prepare(&s, MediaPolicy::WorkingCopy).unwrap();
        assert_eq!(again, p);
        assert_eq!(fs::read(&again.content).unwrap(), b"progress");
        assert_eq!(fs::read(&d1).unwrap(), b"original");
        assert_eq!(
            f.written(),
            [
                "saves/hatari/Game.disks/.emu-rust-disks",
                "saves/hatari/Game.disks/Game.st"
            ]
        );
    }

    #[test]
    fn working_copy_multi_generates_a_relative_playlist() {
        let f = Fixture::new();
        let images = vec![
            f.file("Game (Disk 1 of 2).st", b"one"),
            f.file("Game (Disk 2 of 2).msa", b"two"),
        ];
        let before = snapshot(&images);
        let p = f
            .prepare(&set("Game", images.clone()), MediaPolicy::WorkingCopy)
            .unwrap();
        let work = f.saves().join("Game.disks");
        assert_eq!(p.content, work.join("Game.m3u"));
        assert_eq!(
            fs::read_to_string(&p.content).unwrap(),
            "Game (Disk 1 of 2).st\nGame (Disk 2 of 2).msa\n"
        );
        assert_eq!(p.images[1], work.join("Game (Disk 2 of 2).msa"));
        assert_eq!(snapshot(&images), before);
        let m3u_time = fs::metadata(&p.content).unwrap().modified().unwrap();
        f.prepare(&set("Game", images), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(
            fs::metadata(&p.content).unwrap().modified().unwrap(),
            m3u_time,
            "not rewritten"
        );
    }

    #[test]
    fn same_file_names_from_different_folders_do_not_clash() {
        let f = Fixture::new();
        let a = f.file("a/Disk.st", b"a");
        let b = f.file("b/disk.ST", b"b");
        let p = f
            .prepare(&set("G", vec![a, b]), MediaPolicy::WorkingCopy)
            .unwrap();
        let names: Vec<_> = p
            .images
            .iter()
            .map(|i| i.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["Disk.st", "02 disk.ST"]);
        assert_eq!(fs::read(&p.images[1]).unwrap(), b"b");
    }

    #[test]
    fn zip_stored_out_of_order_is_listed_in_disk_order() {
        let f = Fixture::new();
        let zip = f.file(
            "Bat.zip",
            &build_zip(&[
                (b"Bat (Disk 3 of 3).st", b"3", None),
                (b"Bat (Disk 1 of 3).st", b"1", None),
                (b"Bat (Disk 2 of 3).st", b"2", None),
            ]),
        );
        let p = f
            .prepare(&set("Bat", vec![zip]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(
            fs::read_to_string(&p.content).unwrap(),
            "Bat (Disk 1 of 3).st\nBat (Disk 2 of 3).st\nBat (Disk 3 of 3).st\n"
        );
        assert_eq!(fs::read(&p.images[0]).unwrap(), b"1");
    }

    #[test]
    fn zip_with_several_disks_and_hostile_names() {
        let f = Fixture::new();
        let zip = f.file(
            "Game.zip",
            &build_zip(&[
                (b"../../evil.st", b"1", None),
                (b"/abs/root.st", b"2", None),
                (b"C:\\win\\drive.st", b"3", None),
                (b"readme.txt", b"no", None),
                (b"inner.m3u", b"evil.st\n", None),
                (b"sub/#hash.msa", b"4", None),
                (b"..", b"x", None),
            ]),
        );
        let zip_before = fs::read(&zip).unwrap();
        let p = f
            .prepare(&set("Game", vec![zip.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        let work = f.saves().join("Game.disks");
        let names: Vec<_> = p
            .images
            .iter()
            .map(|i| {
                i.strip_prefix(&work)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        // Unnumbered floppies of one zip: alphabetical, as the library lists them.
        assert_eq!(names, ["_hash.msa", "drive.st", "evil.st", "root.st"]);
        assert_eq!(
            fs::read_to_string(&p.content).unwrap(),
            "_hash.msa\ndrive.st\nevil.st\nroot.st\n"
        );
        assert_eq!(
            f.written(),
            [
                "saves/hatari/Game.disks/.emu-rust-disks",
                "saves/hatari/Game.disks/Game.m3u",
                "saves/hatari/Game.disks/_hash.msa",
                "saves/hatari/Game.disks/drive.st",
                "saves/hatari/Game.disks/evil.st",
                "saves/hatari/Game.disks/root.st",
            ]
        );
        assert!(!f.tmp.path().join("evil.st").exists());
        assert_eq!(fs::read(&zip).unwrap(), zip_before);
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    fn rules(policy: MediaPolicy, direct: &[&str]) -> MediaRules {
        MediaRules {
            media_direct: strs(direct),
            ..MediaRules::new(policy)
        }
    }

    fn disk_control_rules(policy: MediaPolicy) -> MediaRules {
        MediaRules {
            multi_disc: MultiDisc::DiskControl,
            ..MediaRules::new(policy)
        }
    }

    fn cue_exts() -> Vec<String> {
        strs(&["cue", "chd"])
    }

    #[test]
    fn disk_control_gives_first_disk_and_writes_no_playlist() {
        let f = Fixture::new();
        let d1 = f.file("Game (Disc 1).cue", b"a");
        let d2 = f.file("Game (Disc 2).cue", b"b");
        let p = prepare_media(
            &set("Game", vec![d1.clone(), d2.clone()]),
            &disk_control_rules(MediaPolicy::Direct),
            &cue_exts(),
            &f.saves(),
        )
        .unwrap();
        assert_eq!(p.content, d1);
        assert_eq!(p.images, [d1, d2]);
        assert!(p.temp_dir().is_none());
        assert!(f.written().is_empty());
    }

    #[test]
    fn disk_control_single_disk_is_unchanged() {
        let f = Fixture::new();
        let d1 = f.file("Game.cue", b"a");
        let p = prepare_media(
            &set("Game", vec![d1.clone()]),
            &disk_control_rules(MediaPolicy::Direct),
            &cue_exts(),
            &f.saves(),
        )
        .unwrap();
        assert_eq!(p.content, d1);
        assert_eq!(p.images, [d1]);
    }

    #[test]
    fn disk_control_refuses_a_playlist() {
        let f = Fixture::new();
        let d1 = f.file("Game (Disc 1).cue", b"a");
        let d2 = f.file("Game (Disc 2).cue", b"b");
        let m3u = f.file("Game.m3u", b"Game (Disc 1).cue\n");
        let mut with_playlist = set("Game", vec![d1, d2]);
        with_playlist.playlist = Some(m3u);
        let err = prepare_media(
            &with_playlist,
            &disk_control_rules(MediaPolicy::Direct),
            &cue_exts(),
            &f.saves(),
        )
        .unwrap_err();
        assert!(matches!(err, RuntimeError::InvalidMediaSet(_)));
    }

    #[test]
    fn disk_control_refuses_m3u_among_images() {
        let f = Fixture::new();
        let m3u = f.file("Game.m3u", b"Game.cue\n");
        for images in [vec![m3u.clone()], vec![f.file("Game.cue", b"a"), m3u]] {
            let err = prepare_media(
                &set("Game", images),
                &disk_control_rules(MediaPolicy::Direct),
                &cue_exts(),
                &f.saves(),
            )
            .unwrap_err();
            assert!(matches!(err, RuntimeError::InvalidMediaSet(_)));
        }
    }

    fn sha(paths: &[PathBuf]) -> Vec<u32> {
        paths
            .iter()
            .map(|p| crc32fast::hash(&fs::read(p).unwrap()))
            .collect()
    }

    /// §3.5.1 step 2: a zip holding accepted images is extracted even when the core declares `zip`.
    #[test]
    fn zip_of_disks_is_extracted_even_when_the_core_reads_zips() {
        let f = Fixture::new();
        let zip = f.file("Game.zip", &build_zip(&[(b"a.st", b"1", None)]));
        let exts = strs(&["st", "zip"]);
        let before = sha(std::slice::from_ref(&zip));
        let p = prepare_media(
            &set("Game", vec![zip.clone()]),
            &MediaRules::new(MediaPolicy::Direct),
            &exts,
            &f.saves(),
        )
        .unwrap();
        let temp = p.temp_dir().unwrap().to_path_buf();
        assert_eq!(p.content, temp.join("a.st"));
        let p = prepare_media(
            &set("Game", vec![zip.clone()]),
            &MediaRules::new(MediaPolicy::WorkingCopy),
            &exts,
            &f.saves(),
        )
        .unwrap();
        assert_eq!(p.content, f.saves().join("Game.disks/a.st"));
        assert_eq!(sha(&[zip]), before);
    }

    /// §3.5.1 step 3: a zip without accepted image is handed over whole (core with `zip`) or refused.
    #[test]
    fn zip_without_image_is_passed_whole_or_refused() {
        let f = Fixture::new();
        let zip = f.file(
            "Folder.zip",
            &build_zip(&[(b"data.bin", b"1", None), (b"inner.zip", b"z", None)]),
        );
        let with_zip = strs(&["st", "zip"]);
        let p = prepare_media(
            &set("Folder", vec![zip.clone()]),
            &MediaRules::new(MediaPolicy::Direct),
            &with_zip,
            &f.saves(),
        )
        .unwrap();
        assert_eq!(p.content, zip);
        assert!(p.temp_dir().is_none());
        // Working copy: the archive is copied whole, never extracted.
        let p = prepare_media(
            &set("Folder", vec![zip.clone()]),
            &MediaRules::new(MediaPolicy::WorkingCopy),
            &with_zip,
            &f.saves(),
        )
        .unwrap();
        assert_eq!(p.content, f.saves().join("Folder.disks/Folder.zip"));
        assert_eq!(fs::read(&p.content).unwrap(), fs::read(&zip).unwrap());
        for policy in [MediaPolicy::Direct, MediaPolicy::WorkingCopy] {
            let err = f
                .prepare(&set("Folder2", vec![zip.clone()]), policy)
                .unwrap_err();
            assert!(matches!(err, RuntimeError::NoContentInArchive(_)), "{err}");
        }
        // A broken archive: whole for a core reading zips, refused otherwise.
        let broken = f.file("Broken.zip", b"not a zip");
        let p = prepare_media(
            &set("Broken", vec![broken.clone()]),
            &MediaRules::new(MediaPolicy::Direct),
            &with_zip,
            &f.saves(),
        )
        .unwrap();
        assert_eq!(p.content, broken);
        assert!(
            f.prepare(&set("Broken", vec![broken]), MediaPolicy::Direct)
                .is_err()
        );
    }

    /// §3.5.1 step 1: a direct extension is referenced in place (absolute), never copied nor extracted, even a zip.
    #[test]
    fn direct_extensions_are_referenced_in_place() {
        let f = Fixture::new();
        let adf = f.file("Game/Disk 1.adf", b"adf");
        let ipf = f.file("Game/Disk 2.IPF", b"ipf");
        let zip = f.file("Dos/Game.zip", &build_zip(&[(b"game.adf", b"x", None)]));
        let originals = [adf.clone(), ipf.clone(), zip.clone()];
        let before = sha(&originals);
        let exts = strs(&["adf", "ipf", "zip"]);
        let r = rules(MediaPolicy::WorkingCopy, &["ipf", "zip"]);
        let p = prepare_media(
            &set("Game", vec![adf, ipf.clone(), zip.clone()]),
            &r,
            &exts,
            &f.saves(),
        )
        .unwrap();
        let work = f.saves().join("Game.disks");
        assert_eq!(p.work_dir.as_deref(), Some(work.as_path()));
        assert_eq!(
            p.images,
            [work.join("Disk 1.adf"), ipf.clone(), zip.clone()]
        );
        assert_eq!(
            fs::read_to_string(&p.content).unwrap(),
            format!("Disk 1.adf\n{}\n{}\n", ipf.display(), zip.display())
        );
        assert_eq!(
            f.written(),
            [
                "saves/hatari/Game.disks/.emu-rust-disks",
                "saves/hatari/Game.disks/Disk 1.adf",
                "saves/hatari/Game.disks/Game.m3u",
            ]
        );
        // The manifest only knows the copy: the next launch reuses the folder silently.
        let again = prepare_media(&set("Game", originals.to_vec()), &r, &exts, &f.saves()).unwrap();
        assert_eq!(again, p);
        assert_eq!(sha(&originals), before);

        // Only direct sources: no working-copy folder at all; one image = the file itself.
        let single = prepare_media(&set("Solo", vec![ipf.clone()]), &r, &exts, &f.saves()).unwrap();
        assert_eq!(single.content, ipf);
        assert_eq!(single.work_dir, None);
        assert!(single.temp_dir().is_none());
        let two = prepare_media(
            &set("Two", vec![ipf.clone(), zip.clone()]),
            &r,
            &exts,
            &f.saves(),
        )
        .unwrap();
        let temp = two.temp_dir().unwrap().to_path_buf();
        assert_eq!(two.content, temp.join("Two.m3u"));
        assert!(!f.saves().join("Two.disks").exists());
        assert!(two.images.iter().all(|i| i.is_absolute()));
        // A missing direct file is refused.
        let missing = f.roms().join("Gone.ipf");
        assert!(matches!(
            prepare_media(&set("Gone", vec![missing]), &r, &exts, &f.saves()),
            Err(RuntimeError::Io { .. })
        ));
        assert_eq!(sha(&originals), before);
    }

    /// hatari (no `zip`, no direct extension): exactly the 2.0 result.
    #[test]
    fn hatari_non_regression() {
        let f = Fixture::new();
        let st = f.file("G/d1.st", b"1");
        let zip = f.file(
            "G/d2.zip",
            &build_zip(&[(b"d2.msa", b"2", None), (b"x.txt", b"t", None)]),
        );
        let before = sha(&[st.clone(), zip.clone()]);
        let p = f
            .prepare(
                &set("G", vec![st.clone(), zip.clone()]),
                MediaPolicy::WorkingCopy,
            )
            .unwrap();
        let work = f.saves().join("G.disks");
        assert_eq!(p.images, [work.join("d1.st"), work.join("d2.msa")]);
        assert_eq!(fs::read_to_string(&p.content).unwrap(), "d1.st\nd2.msa\n");
        assert_eq!(sha(&[st, zip]), before);
    }

    #[test]
    fn copy_bound_is_max_copy_bytes() {
        let f = Fixture::new();
        let hdf = f.file("Big.hdf", &[0u8; 64]);
        let exts = strs(&["hdf"]);
        let r = MediaRules {
            max_copy_bytes: 63,
            m3u_launch: M3uLaunch::None,
            multi_disc: MultiDisc::Playlist,
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let err = prepare_media(&set("Big", vec![hdf.clone()]), &r, &exts, &f.saves()).unwrap_err();
        assert!(matches!(err, RuntimeError::InvalidMediaSet(_)), "{err}");
        assert!(f.written().iter().all(|w| !w.ends_with(".hdf")));
        let r = MediaRules {
            max_copy_bytes: 64,
            m3u_launch: M3uLaunch::None,
            multi_disc: MultiDisc::Playlist,
            ..r
        };
        let p = prepare_media(&set("Big", vec![hdf]), &r, &exts, &f.saves()).unwrap();
        assert_eq!(fs::read(&p.content).unwrap().len(), 64);
        const { assert!(MAX_COPY_BYTES > Limits::DEFAULT.max_size) };
    }

    #[test]
    fn user_playlist_keeps_only_white_listed_lines() {
        let f = Fixture::new();
        f.file("g/a.adf", b"a");
        f.file("g/b.adf", b"b");
        let ipf = f.file("g/c.ipf", b"c");
        let m3u = f.file(
            "g/Game.m3u",
            b"#EXTM3U\n# comment\na.adf|Disk A\n#SAVEDISK:Save\n#COMMAND:RUN\"DISC\n#LABEL:Side B\nb.adf\nc.ipf|Prog\n#EXTINF:x\n",
        );
        let before = sha(std::slice::from_ref(&m3u));
        let exts = strs(&["adf", "ipf", "m3u"]);
        let r = rules(MediaPolicy::WorkingCopy, &["ipf"]);
        let p = prepare_media(&set("Game", vec![m3u.clone()]), &r, &exts, &f.saves()).unwrap();
        let work = f.saves().join("Game.disks");
        assert_eq!(p.content, work.join("Game.m3u"));
        assert_eq!(
            fs::read_to_string(&p.content).unwrap(),
            format!(
                "a.adf|Disk A\n#SAVEDISK:Save\n#LABEL:Side B\nb.adf\n{}|Prog\n",
                ipf.display()
            )
        );
        assert_eq!(p.images, [work.join("a.adf"), work.join("b.adf"), ipf]);
        assert_eq!(sha(&[m3u]), before);
        // `# comment`, `#COMMAND:`, `#EXTINF:` (`#EXTM3U` is not counted).
        assert_eq!(p.dropped_lines, 3);

        // One entry plus `#SAVEDISK:`: the playlist is still generated (the core must see the line).
        let one = f.file("h/One.m3u", b"#SAVEDISK:\nx.adf\n");
        f.file("h/x.adf", b"x");
        let p = prepare_media(&set("One", vec![one]), &r, &exts, &f.saves()).unwrap();
        assert_eq!(
            fs::read_to_string(&p.content).unwrap(),
            "#SAVEDISK:\nx.adf\n"
        );
        // One entry, nothing to keep: the copy itself (2.0).
        let plain = f.file("i/Plain.m3u", b"#EXTM3U\ny.adf|Label\n");
        f.file("i/y.adf", b"y");
        let p = prepare_media(&set("Plain", vec![plain]), &r, &exts, &f.saves()).unwrap();
        assert_eq!(p.content, f.saves().join("Plain.disks/y.adf"));

        // Hostile kept lines (too long, control characters) are dropped, never copied.
        let long = format!(
            "#SAVEDISK:{}\nz.adf|{}\nz2.adf|ok\x07\n",
            "x".repeat(300),
            "l".repeat(300)
        );
        f.file("j/z.adf", b"z");
        f.file("j/z2.adf", b"w");
        let hostile = f.file("j/H.m3u", long.as_bytes());
        let p = prepare_media(&set("H", vec![hostile]), &r, &exts, &f.saves()).unwrap();
        assert_eq!(fs::read_to_string(&p.content).unwrap(), "z.adf\nz2.adf\n");
    }

    #[test]
    fn zip_slip_links_and_nested_archives_never_escape() {
        use std::io::Write as _;
        let f = Fixture::new();
        let path = f.roms().join("Evil.zip");
        let mut w = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        w.add_symlink("link.st", "/etc/passwd", opts).unwrap();
        w.start_file("../../../escape.st", opts).unwrap();
        w.write_all(b"e").unwrap();
        w.start_file("nested.zip", opts).unwrap();
        w.write_all(b"z").unwrap();
        w.start_file("d.7z", opts).unwrap();
        w.write_all(b"7").unwrap();
        w.finish().unwrap();
        let before = sha(std::slice::from_ref(&path));
        let exts = strs(&["st", "zip", "7z"]);
        let p = prepare_media(
            &set("Evil", vec![path.clone()]),
            &MediaRules::new(MediaPolicy::WorkingCopy),
            &exts,
            &f.saves(),
        )
        .unwrap();
        let work = f.saves().join("Evil.disks");
        assert_eq!(p.images, [work.join("escape.st")]);
        assert_eq!(fs::read(&p.images[0]).unwrap(), b"e");
        assert!(!f.tmp.path().join("escape.st").exists());
        assert!(!work.join("link.st").exists());
        assert_eq!(sha(&[path]), before);
    }

    #[test]
    fn set_total_is_bounded_by_max_copy_bytes() {
        let f = Fixture::new();
        let rules = MediaRules {
            max_copy_bytes: 150,
            m3u_launch: M3uLaunch::None,
            multi_disc: MultiDisc::Playlist,
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let zip = f.file(
            "Two.zip",
            &build_zip(&[(b"a.st", &[1u8; 100], None), (b"b.st", &[2u8; 100], None)]),
        );
        let err = prepare_media(&set("Two", vec![zip]), &rules, &exts(), &f.saves()).unwrap_err();
        assert!(matches!(err, RuntimeError::InvalidMediaSet(_)), "{err}");
        let a = f.file("A.st", &[1u8; 100]);
        let b = f.file("B.st", &[2u8; 100]);
        let err = prepare_media(
            &set("Plain", vec![a.clone(), b]),
            &rules,
            &exts(),
            &f.saves(),
        )
        .unwrap_err();
        assert!(matches!(err, RuntimeError::InvalidMediaSet(_)), "{err}");
        // Within the total: accepted.
        prepare_media(&set("One", vec![a]), &rules, &exts(), &f.saves()).unwrap();
    }

    /// Invariant: a zip the inspection refuses is still handed over whole when the core reads zips (2.0).
    #[test]
    fn uninspectable_zip_is_passed_whole_when_the_core_reads_zips() {
        let f = Fixture::new();
        let bad = f.file("Broken.zip", b"PK-not-really-a-zip");
        let with_zip = strs(&["st", "zip"]);
        let p = prepare_media(
            &set("Broken", vec![bad.clone()]),
            &MediaRules::new(MediaPolicy::WorkingCopy),
            &with_zip,
            &f.saves(),
        )
        .unwrap();
        assert_eq!(p.content, f.saves().join("Broken.disks/Broken.zip"));
        assert_eq!(fs::read(&p.content).unwrap(), fs::read(&bad).unwrap());
        // Without `zip`, the same archive is refused.
        assert!(
            prepare_media(
                &set("Broken2", vec![bad]),
                &MediaRules::new(MediaPolicy::WorkingCopy),
                &exts(),
                &f.saves(),
            )
            .is_err()
        );
    }

    #[test]
    fn reset_does_not_reach_the_saves_of_a_longer_game_name() {
        let f = Fixture::new();
        let dir = f.saves();
        for name in ["X.save1.adf", "X.saveY.save1.adf", "X.save.save1.adf"] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        let removed = reset_core_game_files(&dir, "X", &strs(&["{game}.save*.adf"])).unwrap();
        assert_eq!(removed, [dir.join("X.save1.adf")]);
        let removed = reset_core_game_files(&dir, "X.saveY", &strs(&["{game}.save*.adf"])).unwrap();
        assert_eq!(removed, [dir.join("X.saveY.save1.adf")]);
    }

    #[test]
    fn reset_core_game_files_follows_the_patterns() {
        let f = Fixture::new();
        let dir = f.saves();
        for name in [
            "Game.save0.adf",
            "Game.save12.adf",
            "Game.srm",
            "Game2.save0.adf",
            "Other.save0.adf",
            "Game.save0.adf.bak",
        ] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        fs::create_dir_all(dir.join("Game.save9.adf")).unwrap();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/Game.save1.adf"), b"x").unwrap();
        let outside = f.file("Game.save3.adf", b"user");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, dir.join("Game.save5.adf")).unwrap();
        let patterns = strs(&["{game}.save*.adf"]);
        let removed = reset_core_game_files(&dir, "Game", &patterns).unwrap();
        assert_eq!(
            removed,
            [dir.join("Game.save0.adf"), dir.join("Game.save12.adf")]
        );
        for kept in [
            "Game.srm",
            "Game2.save0.adf",
            "Other.save0.adf",
            "Game.save0.adf.bak",
            "sub/Game.save1.adf",
        ] {
            assert!(dir.join(kept).exists(), "{kept}");
        }
        assert!(dir.join("Game.save9.adf").is_dir());
        assert_eq!(fs::read(&outside).unwrap(), b"user");
        assert!(
            reset_core_game_files(&dir, "Game", &patterns)
                .unwrap()
                .is_empty()
        );
        // `{game}` without `*`; a `*` in the game name is literal.
        // `*` is not a valid file name character on Windows.
        #[cfg(unix)]
        {
            fs::write(dir.join("St*r.brm"), b"x").unwrap();
            fs::write(dir.join("Star.brm"), b"x").unwrap();
            let removed = reset_core_game_files(&dir, "St*r", &strs(&["{game}.brm"])).unwrap();
            assert_eq!(removed, [dir.join("St*r.brm")]);
            assert!(dir.join("Star.brm").exists());
        }
        // Refused patterns: nothing deleted.
        for bad in [
            "../{game}.adf",
            "sub/*",
            "a/b/c/{game}.srm",
            "Sub/{game}.srm",
            "a/../{game}.srm",
            "/{game}.srm",
            "a//{game}.srm",
            "{game}/x",
            "{game}\\x",
            "*.*{game}",
            "*.adf",
            "",
            "C:{game}",
        ] {
            let err = reset_core_game_files(&dir, "Game", &strs(&["{game}.srm", bad])).unwrap_err();
            assert!(matches!(err, RuntimeError::InvalidMediaSet(_)), "{bad}");
        }
        for bad_name in ["", "..", "a/b", "a\\b"] {
            assert!(
                reset_core_game_files(&dir, bad_name, &patterns).is_err(),
                "{bad_name}"
            );
        }
        assert!(dir.join("Game.srm").exists());
        // Missing folder: nothing to do.
        assert!(
            reset_core_game_files(&dir.join("none"), "Game", &patterns)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn reset_core_game_files_walks_literal_subfolders() {
        let f = Fixture::new();
        let dir = f.saves();
        let per = dir.join("opera/per_game");
        fs::create_dir_all(&per).unwrap();
        fs::create_dir_all(dir.join("opera/shared")).unwrap();
        for name in ["Game.0.srm", "Game.1.srm", "Game2.0.srm", "Game.0.srm.bak"] {
            fs::write(per.join(name), b"x").unwrap();
        }
        fs::write(dir.join("opera/shared/nvram.0.srm"), b"x").unwrap();
        fs::write(dir.join("Game.0.srm"), b"top").unwrap();
        fs::write(dir.join("opera/Game.0.srm"), b"mid").unwrap();
        let removed = reset_core_game_files(
            &dir,
            "Game",
            &strs(&["opera/per_game/{game}.*.srm", "opera/per_game/{game}.*.srm"]),
        )
        .unwrap();
        assert_eq!(removed, [per.join("Game.0.srm"), per.join("Game.1.srm")]);
        for kept in [
            "opera/per_game/Game2.0.srm",
            "opera/per_game/Game.0.srm.bak",
            "opera/shared/nvram.0.srm",
            "Game.0.srm",
            "opera/Game.0.srm",
        ] {
            assert!(dir.join(kept).exists(), "{kept}");
        }
        // One folder level, and a missing folder, are fine.
        let removed = reset_core_game_files(
            &dir,
            "Game",
            &strs(&["opera/{game}.*.srm", "x/y/{game}.srm"]),
        )
        .unwrap();
        assert_eq!(removed, [dir.join("opera/Game.0.srm")]);
    }

    #[cfg(unix)]
    #[test]
    fn reset_core_game_files_never_leaves_the_saves_folder() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        let dir = f.saves();
        let outside = f.tmp.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("Game.0.srm"), b"user").unwrap();
        // Intermediate and last folder are links; a file stands in for a folder.
        symlink(&outside, dir.join("opera")).unwrap();
        fs::write(dir.join("flat"), b"x").unwrap();
        let removed = reset_core_game_files(
            &dir,
            "Game",
            &strs(&[
                "opera/{game}.*.srm",
                "opera/per_game/{game}.*.srm",
                "flat/{game}.srm",
            ]),
        )
        .unwrap();
        assert!(removed.is_empty());
        assert_eq!(fs::read(outside.join("Game.0.srm")).unwrap(), b"user");
        fs::remove_file(dir.join("opera")).unwrap();
        fs::create_dir_all(dir.join("opera")).unwrap();
        symlink(&outside, dir.join("opera/per_game")).unwrap();
        let removed =
            reset_core_game_files(&dir, "Game", &strs(&["opera/per_game/{game}.*.srm"])).unwrap();
        assert!(removed.is_empty());
        assert!(outside.join("Game.0.srm").exists());
    }

    #[test]
    fn disk_full_is_reported_as_such() {
        let full = RuntimeError::Io {
            path: PathBuf::from("/x/a.adf"),
            source: io::Error::from(io::ErrorKind::StorageFull),
        };
        assert!(
            matches!(disk_full(full), RuntimeError::DiskFull { path } if path == Path::new("/x/a.adf"))
        );
        let other = RuntimeError::Io {
            path: PathBuf::from("/x"),
            source: io::Error::from(io::ErrorKind::PermissionDenied),
        };
        assert!(matches!(disk_full(other), RuntimeError::Io { .. }));
    }

    #[test]
    fn zip_entry_lying_about_its_size_is_refused() {
        let f = Fixture::new();
        let zip = f.file("Big.zip", &build_zip(&[(b"big.st", &[7u8; 100], Some(10))]));
        let limits = Limits {
            max_size: 50,
            ..Limits::DEFAULT
        };
        let wc = MediaRules::new(MediaPolicy::WorkingCopy);
        let err =
            prepare_limited(&set("Big", vec![zip]), &wc, &exts(), &f.saves(), limits).unwrap_err();
        // The reader stops at the declared size and the CRC then fails: refused either way.
        assert!(
            matches!(
                err,
                RuntimeError::ContentTooLarge { .. } | RuntimeError::Archive { .. }
            ),
            "{err}"
        );
        let declared_too_big = f.file("Big2.zip", &build_zip(&[(b"big.st", &[7u8; 100], None)]));
        let err = prepare_limited(
            &set("Big2", vec![declared_too_big]),
            &wc,
            &exts(),
            &f.saves(),
            limits,
        )
        .unwrap_err();
        assert!(matches!(err, RuntimeError::ContentTooLarge { .. }), "{err}");
        // Whole files are bounded by `max_copy_bytes` (2 GiB by default, for `.hdf`), not by the zip limits.
        let plain = f.file("Plain.st", &[1u8; 100]);
        let small = MediaRules {
            max_copy_bytes: 99,
            m3u_launch: M3uLaunch::None,
            multi_disc: MultiDisc::Playlist,
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let err = prepare_limited(
            &set("P", vec![plain.clone()]),
            &small,
            &exts(),
            &f.saves(),
            limits,
        )
        .unwrap_err();
        assert!(matches!(err, RuntimeError::InvalidMediaSet(_)), "{err}");
        assert_eq!(f.written(), Vec::<String>::new(), "no partial copy left");
    }

    #[test]
    fn too_many_images_or_none() {
        let f = Fixture::new();
        let many: Vec<_> = (0..=MAX_MEDIA_IMAGES)
            .map(|i| f.file(&format!("{i}.st"), b"x"))
            .collect();
        assert!(matches!(
            f.prepare(&set("G", many), MediaPolicy::WorkingCopy),
            Err(RuntimeError::InvalidMediaSet(_))
        ));
        let names: Vec<String> = (0..=MAX_MEDIA_IMAGES).map(|i| format!("{i}.st")).collect();
        let entries: Vec<(&[u8], &[u8], Option<u32>)> = names
            .iter()
            .map(|n| (n.as_bytes(), &b"x"[..], None))
            .collect();
        let zip = f.file("Many.zip", &build_zip(&entries));
        assert!(matches!(
            f.prepare(&set("M", vec![zip]), MediaPolicy::Direct),
            Err(RuntimeError::InvalidMediaSet(_))
        ));
        assert!(matches!(
            f.prepare(&set("E", Vec::new()), MediaPolicy::Direct),
            Err(RuntimeError::InvalidMediaSet(_))
        ));
        let empty = f.file("Empty.zip", &build_zip(&[(b"notes.txt", b"x", None)]));
        assert!(matches!(
            f.prepare(&set("Z", vec![empty]), MediaPolicy::Direct),
            Err(RuntimeError::NoContentInArchive(_))
        ));
    }

    #[test]
    fn direct_passes_files_through_and_keeps_extractions_private() {
        let f = Fixture::new();
        let d1 = f.file("d1.st", b"1");
        let single = f
            .prepare(&set("One", vec![d1.clone()]), MediaPolicy::Direct)
            .unwrap();
        assert_eq!(single.content, d1);
        assert_eq!(single.work_dir, None);
        assert!(single.temp_dir().is_none());

        let zip = f.file("d2.zip", &build_zip(&[(b"d2.st", b"2", None)]));
        let p = f
            .prepare(&set("Two", vec![d1.clone(), zip]), MediaPolicy::Direct)
            .unwrap();
        let temp = p.temp_dir().unwrap().to_path_buf();
        assert_eq!(p.images, [d1.clone(), temp.join("d2.st")]);
        assert_eq!(p.content, temp.join("Two.m3u"));
        assert_eq!(
            fs::read_to_string(&p.content).unwrap(),
            format!("{}\n{}\n", d1.display(), temp.join("d2.st").display())
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&temp).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        assert_eq!(f.written(), Vec::<String>::new(), "nothing in saves");
        let clone = p.clone();
        drop(p);
        assert!(temp.exists(), "kept by the clone");
        drop(clone);
        assert!(!temp.exists());
    }

    #[test]
    fn user_playlist_direct_is_used_as_is() {
        let f = Fixture::new();
        f.file("sub/a.st", b"a");
        let m3u = f.file("Game.m3u", b"#EXTM3U\nsub/a.st|Disk A\n\nsub/b.st\n");
        let s = MediaSet {
            name: "Game".into(),
            images: Vec::new(),
            playlist: Some(m3u.clone()),
            launch: None,
        };
        let p = f.prepare(&s, MediaPolicy::Direct).unwrap();
        assert_eq!(p.content, m3u);
        assert_eq!(
            p.images,
            [f.roms().join("sub/a.st"), f.roms().join("sub/b.st")]
        );
        // A lone `.m3u` in `images` is the playlist.
        assert_eq!(
            f.prepare(&set("Game", vec![m3u.clone()]), MediaPolicy::Direct)
                .unwrap(),
            p
        );
        // `.m3u8` (DOS) is the same format.
        let m3u8 = f.file("Game.m3u8", b"#EXTM3U\nsub/a.st|Disk A\n\nsub/b.st\n");
        let p8 = f
            .prepare(&set("Game", vec![m3u8.clone()]), MediaPolicy::Direct)
            .unwrap();
        assert_eq!((p8.content, p8.images), (m3u8, p.images));
    }

    #[test]
    fn user_playlist_working_copy_copies_resolved_entries() {
        let f = Fixture::new();
        let a = f.file("sub/a.st", b"a");
        let abs = f.file("elsewhere/b.st", b"b");
        let m3u = f.file(
            "Game.m3u",
            format!("\u{feff}sub\\a.st\r\n# comment\r\n{}\r\n", abs.display()).as_bytes(),
        );
        let p = f
            .prepare(&set("Game", vec![m3u.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        let work = f.saves().join("Game.disks");
        assert_eq!(p.images, [work.join("a.st"), work.join("b.st")]);
        assert_eq!(fs::read_to_string(&p.content).unwrap(), "a.st\nb.st\n");
        assert_eq!(fs::read(&a).unwrap(), b"a");
        assert_eq!(p.content, work.join("Game.m3u"));
        assert_ne!(p.content, m3u);
    }

    #[test]
    fn hostile_playlists_are_refused() {
        let f = Fixture::new();
        f.file("secret.st", b"s");
        for text in [
            "../secret.st\n",
            "sub/../../secret.st\n",
            "\n# only comments\n",
        ] {
            let m3u = f.file("roms2/Game.m3u", text.as_bytes());
            let err = f
                .prepare(&set("Game", vec![m3u]), MediaPolicy::WorkingCopy)
                .unwrap_err();
            assert!(
                matches!(err, RuntimeError::InvalidMediaSet(_)),
                "{text:?}: {err}"
            );
        }
        let long: String = (0..=MAX_MEDIA_IMAGES)
            .map(|i| format!("{i}.st\n"))
            .collect();
        let m3u = f.file("Long.m3u", long.as_bytes());
        assert!(matches!(
            parse_playlist(&m3u),
            Err(RuntimeError::InvalidMediaSet(_))
        ));
        let big = f.file("Big.m3u", &vec![b'#'; MAX_PLAYLIST_BYTES + 1]);
        assert!(matches!(
            parse_playlist(&big),
            Err(RuntimeError::InvalidMediaSet(_))
        ));
        assert_eq!(f.written(), Vec::<String>::new());
    }

    #[test]
    fn reset_removes_only_the_game_copies() {
        let f = Fixture::new();
        let d = f.file("G.st", b"g");
        let other = f.file("H.st", b"h");
        f.prepare(&set("G", vec![d.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        f.prepare(&set("H", vec![other]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert!(reset_work_dir(&f.saves(), &f.saves().join("G.disks"), &[]).unwrap());
        assert!(!reset_work_dir(&f.saves(), &f.saves().join("G.disks"), &[]).unwrap());
        assert_eq!(
            f.written(),
            [
                "saves/hatari/.G.disks.reset",
                "saves/hatari/H.disks/.emu-rust-disks",
                "saves/hatari/H.disks/H.st"
            ]
        );
        assert_eq!(fs::read(&d).unwrap(), b"g");
        f.prepare(&set("A/B", vec![d]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert!(f.saves().join("A_B.disks").is_dir());
        assert!(reset_work_dir(&f.saves(), &f.saves().join("A_B.disks"), &[]).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn reset_never_follows_a_symlinked_folder() {
        let f = Fixture::new();
        let target = f.tmp.path().join("precious");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("keep.st"), b"k").unwrap();
        std::os::unix::fs::symlink(&target, f.saves().join("G.disks")).unwrap();
        let link = f.saves().join("G.disks");
        let refused = reset_work_dir(&f.saves(), &link, &["keep.st".to_owned()]);
        assert!(
            matches!(refused, Err(RuntimeError::LastCopy)),
            "{refused:?}"
        );
        assert!(link.is_symlink());
        assert!(target.join("keep.st").exists());
    }

    #[test]
    fn legacy_folder_copy_of_another_size_is_not_adopted() {
        let f = Fixture::new();
        let src = f.file("G/Disk 1.st", b"mine");
        let dir = f.saves().join("G.disks");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Disk 1.st"), b"someone else's disk").unwrap();
        let p = f
            .prepare(&set("G", vec![src.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(
            fs::read(dir.join("Disk 1.st")).unwrap(),
            b"someone else's disk"
        );
        assert_ne!(p.images[0], dir.join("Disk 1.st"));
        assert_eq!(fs::read(&p.images[0]).unwrap(), b"mine");
        // Same size: adopted as before.
        let dir2 = f.saves().join("H.disks");
        fs::create_dir_all(&dir2).unwrap();
        fs::write(dir2.join("Disk 1.st"), b"prog").unwrap();
        let q = f
            .prepare(&set("H", vec![src]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(q.images[0], dir2.join("Disk 1.st"));
        assert_eq!(fs::read(&q.images[0]).unwrap(), b"prog");
    }

    #[test]
    fn remembered_added_disks_are_never_forgotten() {
        let f = Fixture::new();
        let src = f.file("G/Disk 1.st", b"mine");
        let p = f
            .prepare(&set("G", vec![src.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        let dir = p.work_dir.unwrap();
        let manifest = dir.join(MANIFEST_NAME);
        let mut text = fs::read_to_string(&manifest).unwrap();
        for i in 0..100 {
            fs::write(dir.join(format!("add{i:03}.st")), b"x").unwrap();
            text.push_str(&format!(
                "added\tadd{i:03}.st\t\t1\t-\t00000001\t/nowhere{i}\n"
            ));
        }
        fs::write(&manifest, text).unwrap();
        f.prepare(&set("G", vec![src]), MediaPolicy::WorkingCopy)
            .unwrap();
        let DirState::Manifest(Manifest { entries, .. }) =
            workcopy::inspect(&dir, is_disk_file_name).unwrap()
        else {
            panic!("manifest unreadable after rewrite");
        };
        let added: Vec<_> = entries
            .iter()
            .filter(|e| e.origin == Origin::Added)
            .collect();
        assert_eq!(
            added.len(),
            100,
            "nothing forgotten within the manifest's bound"
        );
        assert_eq!(added.first().unwrap().copy, "add000.st");
        assert_eq!(added.last().unwrap().copy, "add099.st");
        // A manifest at its bound refuses one more added disk rather than dropping one.
        let extra = f.file("More/Extra.st", b"more");
        let mut text = fs::read_to_string(&manifest).unwrap();
        for i in 100..workcopy::MAX_MANIFEST_ENTRIES - 1 {
            fs::write(dir.join(format!("add{i:03}.st")), b"x").unwrap();
            text.push_str(&format!(
                "added\tadd{i:03}.st\t\t1\t-\t00000001\t/nowhere{i}\n"
            ));
        }
        fs::write(&manifest, &text).unwrap();
        assert!(matches!(
            add_copy(&dir, &extra, &[]),
            Err(RuntimeError::DiskListFull { .. })
        ));
        assert_eq!(fs::read_to_string(&manifest).unwrap(), text);
    }

    #[test]
    fn quick_match_recognises_the_own_folder_without_hashing() {
        let f = Fixture::new();
        let one = f.file("A/d.st", b"one");
        let two = f.file("B/d.st", b"two");
        let first = f
            .prepare(&set("d", vec![one.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        let second = f
            .prepare(&set("d", vec![two.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        let state = |p: &PreparedMedia| {
            let dir = p.work_dir.clone().unwrap();
            let DirState::Manifest(Manifest { entries: e, .. }) =
                workcopy::inspect(&dir, is_disk_file_name).unwrap()
            else {
                panic!()
            };
            let present = workcopy::present(&dir, &e).unwrap();
            (e, present)
        };
        let (e1, p1) = state(&first);
        let (e2, p2) = state(&second);
        with_means(|means| {
            let plan = Plan::new(
                &[two],
                &exts(),
                Limits::DEFAULT,
                MAX_MEDIA_IMAGES,
                MAX_COPY_BYTES,
                None,
                means,
            )
            .unwrap();
            assert!(plan.quick_match(&e2, &p2));
            assert!(!plan.quick_match(&e1, &p1));
        });
    }

    #[test]
    fn playlist_refuses_control_characters_and_non_utf8() {
        let f = Fixture::new();
        f.file("a.st", b"a");
        for bytes in [
            &b"a\x01.st\n"[..],
            b"a\x1b[2J.st\n",
            b"a\x7f.st\n",
            b"a.st\xff\n",
            b"\xff\xfe#x\na.st\n",
        ] {
            let m3u = f.file("List.m3u", bytes);
            assert!(
                matches!(parse_playlist(&m3u), Err(RuntimeError::InvalidMediaSet(_))),
                "{bytes:?}"
            );
        }
        // Shown as it is, in the Journal too: the file, not its folder.
        for bytes in [&b"a\x01.st\n"[..], b"\xff\n", b"../b/a.st\n", b"# none\n"] {
            let m3u = f.file("lists/List.m3u", bytes);
            let said = parse_playlist(&m3u).unwrap_err().to_string();
            assert!(said.contains("List.m3u"), "{said}");
            assert!(
                !said.contains(&*m3u.parent().unwrap().to_string_lossy()),
                "{said}"
            );
        }
        let ok = f.file("Ok.m3u", b"\xef\xbb\xbf# c\r\na.st|label\r\n");
        assert_eq!(parse_playlist(&ok).unwrap().len(), 1);
    }

    #[test]
    fn homonymous_games_get_their_own_copies() {
        let f = Fixture::new();
        let one = f.file("Jeu1/disk1.st", b"jeu1");
        let two = f.file("Jeu2/disk1.st", b"jeu2");
        let first = f
            .prepare(&set("disk1", vec![one.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(first.notice, None);
        fs::write(&first.content, b"progress 1").unwrap();
        let second = f
            .prepare(&set("disk1", vec![two.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(second.work_dir, Some(f.saves().join("disk1 (2).disks")));
        assert_eq!(second.notice, Some(WorkDirNotice::SameName));
        assert_eq!(fs::read(&second.content).unwrap(), b"jeu2");
        assert_eq!(fs::read(&first.content).unwrap(), b"progress 1");
        fs::write(&second.content, b"progress 2").unwrap();
        // Later launches find their folder again, silently, whatever the order.
        for (src, progress, dir) in [
            (&two, &b"progress 2"[..], "disk1 (2).disks"),
            (&one, b"progress 1", "disk1.disks"),
        ] {
            let p = f
                .prepare(&set("disk1", vec![src.clone()]), MediaPolicy::WorkingCopy)
                .unwrap();
            assert_eq!(p.work_dir, Some(f.saves().join(dir)));
            assert_eq!(p.notice, None);
            assert_eq!(fs::read(&p.content).unwrap(), progress);
        }
        // Resetting the first folder does not hand the second game's copies to the first one.
        assert!(reset_work_dir(&f.saves(), first.work_dir.as_ref().unwrap(), &[]).unwrap());
        let again = f
            .prepare(&set("disk1", vec![one]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(again.work_dir, first.work_dir);
        assert_eq!(again.notice, None);
        assert_eq!(fs::read(&again.content).unwrap(), b"jeu1");
        assert_eq!(fs::read(&second.content).unwrap(), b"progress 2");
    }

    #[test]
    fn replaced_source_never_reuses_the_old_progress() {
        let f = Fixture::new();
        let d1 = f.file("G/d1.st", b"v1 disk 1");
        let d2 = f.file("G/d2.st", b"v1 disk 2");
        let s = set("G", vec![d1.clone(), d2.clone()]);
        let p = f.prepare(&s, MediaPolicy::WorkingCopy).unwrap();
        fs::write(&p.images[0], b"progress").unwrap();
        // Same size, other content (a fixed dump). Only the content decides: same size, so the CRC32 is read.
        let mtime =
            fs::metadata(&d2).unwrap().modified().unwrap() + std::time::Duration::from_secs(10);
        fs::write(&d2, b"v2 disk 2").unwrap();
        fs::File::options()
            .write(true)
            .open(&d2)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
        let q = f.prepare(&s, MediaPolicy::WorkingCopy).unwrap();
        assert_eq!(q.work_dir, Some(f.saves().join("G (2).disks")));
        assert_eq!(
            q.notice,
            Some(WorkDirNotice::SourceChanged {
                previous: f.saves().join("G.disks")
            })
        );
        assert_eq!(
            snapshot(&q.images),
            [b"v1 disk 1".to_vec(), b"v2 disk 2".to_vec()]
        );
        assert_eq!(fs::read(&p.images[0]).unwrap(), b"progress");
        assert_eq!(fs::read(&p.images[1]).unwrap(), b"v1 disk 2");
        let again = f.prepare(&s, MediaPolicy::WorkingCopy).unwrap();
        assert_eq!(again.work_dir, q.work_dir);
        assert_eq!(again.notice, None);
    }

    #[test]
    fn moved_touched_or_extended_sets_keep_their_copies() {
        let f = Fixture::new();
        let d1 = f.file("G/d1.st", b"disk 1");
        let p = f
            .prepare(&set("G", vec![d1.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        fs::write(&p.content, b"progress").unwrap();
        // Moved elsewhere with the same content, then touched.
        let moved = f.file("Moved/d1.st", b"disk 1");
        fs::remove_file(&d1).unwrap();
        fs::File::options()
            .write(true)
            .open(&moved)
            .unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
            .unwrap();
        let q = f
            .prepare(&set("G", vec![moved.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(
            (q.work_dir.clone(), q.notice.clone()),
            (p.work_dir.clone(), None)
        );
        assert_eq!(fs::read(&q.content).unwrap(), b"progress");
        // A disk joins the set: same folder, the new disk gets its copy.
        let d2 = f.file("Moved/d2.st", b"disk 2");
        let r = f
            .prepare(&set("G", vec![moved.clone(), d2]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(r.work_dir, p.work_dir);
        assert_eq!(
            snapshot(&r.images),
            [b"progress".to_vec(), b"disk 2".to_vec()]
        );
        // ... and leaves it: the folder now records it, so the shorter set gets new copies.
        let s = f
            .prepare(&set("G", vec![moved]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(s.work_dir, Some(f.saves().join("G (2).disks")));
        assert!(matches!(
            s.notice,
            Some(WorkDirNotice::SourceChanged { .. })
        ));
        assert_eq!(fs::read(&r.images[0]).unwrap(), b"progress");
    }

    #[test]
    fn folder_without_manifest_is_adopted_once_then_recorded() {
        let f = Fixture::new();
        let d = f.file("Old/Game.st", b"original");
        let work = f.saves().join("Game.disks");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("Game.st"), b"progress").unwrap();
        let p = f
            .prepare(&set("Game", vec![d.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(
            (p.work_dir.as_deref(), p.notice.clone()),
            (Some(work.as_path()), None)
        );
        assert_eq!(fs::read(&p.content).unwrap(), b"progress");
        assert!(work.join(MANIFEST_NAME).is_file());
        // Recorded for this source: another game with the same name no longer gets it.
        let other = f.file("Other/Game.st", b"other");
        let q = f
            .prepare(&set("Game", vec![other]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(q.notice, Some(WorkDirNotice::SameName));
        assert_eq!(fs::read(&q.content).unwrap(), b"other");
        assert_eq!(fs::read(&p.content).unwrap(), b"progress");
    }

    #[test]
    fn unreadable_manifest_or_non_folder_is_left_alone() {
        let f = Fixture::new();
        let d = f.file("Game.st", b"g");
        let work = f.saves().join("Game.disks");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join(MANIFEST_NAME), b"garbage").unwrap();
        fs::write(work.join("Game.st"), b"keep").unwrap();
        fs::write(f.saves().join("Game (2).disks"), b"a file").unwrap();
        let p = f
            .prepare(&set("Game", vec![d]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(p.work_dir, Some(f.saves().join("Game (3).disks")));
        assert_eq!(p.notice, Some(WorkDirNotice::SameName));
        assert_eq!(fs::read(work.join("Game.st")).unwrap(), b"keep");
        assert_eq!(fs::read(work.join(MANIFEST_NAME)).unwrap(), b"garbage");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_place_of_a_copy_is_never_adopted() {
        let f = Fixture::new();
        let d = f.file("Game.st", b"g");
        let target = f.tmp.path().join("precious.st");
        fs::write(&target, b"precious").unwrap();
        let work = f.saves().join("Game.disks");
        fs::create_dir_all(&work).unwrap();
        std::os::unix::fs::symlink(&target, work.join("Game.st")).unwrap();
        // Pre-manifest folder: the name is taken by the link, the copy goes next to it.
        let p = f
            .prepare(&set("Game", vec![d.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(p.content, work.join("01 Game.st"));
        assert_eq!(fs::read(&p.content).unwrap(), b"g");
        // Recorded copy replaced by a link: not progress of ours, a new copy is made.
        fs::remove_file(&p.content).unwrap();
        std::os::unix::fs::symlink(&target, &p.content).unwrap();
        let q = f
            .prepare(&set("Game", vec![d]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(q.work_dir.as_deref(), Some(work.as_path()));
        assert_ne!(q.content, p.content);
        assert_eq!(fs::read(&q.content).unwrap(), b"g");
        assert_eq!(fs::read(&target).unwrap(), b"precious");
        // A link in place of the folder is skipped too.
        let other = f.tmp.path().join("elsewhere");
        fs::create_dir_all(&other).unwrap();
        std::os::unix::fs::symlink(&other, f.saves().join("H.disks")).unwrap();
        let h = f.file("H.st", b"h");
        let r = f
            .prepare(&set("H", vec![h]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(r.work_dir, Some(f.saves().join("H (2).disks")));
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
    }

    #[test]
    fn disk_added_from_the_menu_is_reused_in_later_sessions() {
        let f = Fixture::new();
        let own = f.file("Game/Disk 1.st", b"own");
        let extra = f.file("Extras/Save.st", b"blank");
        let other = f.file("Other/Save.st", b"other");
        let p = f
            .prepare(&set("Game", vec![own.clone()]), MediaPolicy::WorkingCopy)
            .unwrap();
        let work = p.work_dir.clone().unwrap();
        let add = |src: &Path, known: &[PathBuf]| add_copy(&work, src, known).unwrap();
        let added = add(&extra, &p.images);
        assert_eq!(added, work.join("Save.st"));
        fs::write(&added, b"saved game").unwrap();
        // Next session: same source, same copy and progress; the set itself is unaffected.
        let p2 = f
            .prepare(&set("Game", vec![own]), MediaPolicy::WorkingCopy)
            .unwrap();
        assert_eq!(p2.work_dir, p.work_dir);
        assert_eq!(add(&extra, &p2.images), added);
        assert_eq!(fs::read(&added).unwrap(), b"saved game");
        // Another source with the same name, or the same one twice in a session: separate copies.
        let o = add(&other, &p2.images);
        assert_ne!(o, added);
        assert_eq!(fs::read(&o).unwrap(), b"other");
        let mut known = p2.images.clone();
        known.push(added.clone());
        let twice = add(&extra, &known);
        assert_ne!(twice, added);
        assert_eq!(fs::read(&twice).unwrap(), b"blank");
    }

    #[test]
    fn reset_work_dir_only_takes_a_disks_folder_of_the_core() {
        let f = Fixture::new();
        let elsewhere = f.tmp.path().join("x.disks");
        fs::create_dir_all(&elsewhere).unwrap();
        for bad in [
            elsewhere.clone(),
            f.saves().join("Game"),
            f.saves().join(".disks"),
        ] {
            assert!(
                matches!(
                    reset_work_dir(&f.saves(), &bad, &[]),
                    Err(RuntimeError::RemovalRefused { .. })
                ),
                "{}",
                bad.display()
            );
        }
        assert!(elsewhere.exists());
        assert!(!reset_work_dir(&f.saves(), &f.saves().join("G (2).disks"), &[]).unwrap());
    }

    #[test]
    fn disk_file_names() {
        assert_eq!(disk_file_name("#1.st"), "_1.st");
        assert_eq!(disk_file_name(".."), "disk");
        assert_eq!(disk_file_name("a/b.st"), "a_b.st");
    }
}
