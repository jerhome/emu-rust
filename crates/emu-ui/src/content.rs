//! From the files of a game to the `ContentSpec` the runtime loads (ADR 0015 §5). Pure, tested.

use std::path::{Component, Path, PathBuf};

use emu_assets::cores::{
    CoreId, CoreInfo, CoreMediaPolicy, CorePreferences, M3uLaunchPref, MultiDiscPref, SaveScopePref,
};
use emu_library::{ARCADE_ID, SystemInfo, SystemKind};
use emu_runtime::{
    AddedRules, ContentSpec, ExtractedDisc, GameIdentity, M3uLaunch, MediaPolicy, MediaRules,
    MediaSet, MultiDisc, SaveScope,
};

use crate::FirstDisk;
use crate::lang::Tr;
use crate::launch_firmware::is_added_disc_machine;
use crate::library::arcade_text;

/// What to boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameContent {
    /// One file (1.0), the disks of one game in order, or one `.m3u`.
    Files(Vec<PathBuf>),
    /// No content (`SET_SUPPORT_NO_GAME`): the computer's desktop.
    NoGame,
    /// Unpacked game folder (DOS, design v4.0 §4), checked by `computer::dos::spec_for_content` (folder policy of
    /// the core, `start` at the root). `start`: program chosen for this launch (`[dos] start` or « Lancer un autre
    /// programme… »).
    Folder { dir: PathBuf, start: Option<String> },
}

impl GameContent {
    /// First file, if any (pad style detection, logs).
    pub fn first(&self) -> Option<&Path> {
        match self {
            Self::Files(f) => f.first().map(PathBuf::as_path),
            Self::NoGame => None,
            Self::Folder { dir, .. } => Some(dir),
        }
    }
}

/// `.m3u` or `.m3u8` (same format, UTF-8: design v4.0 §10 n° 14).
pub(crate) fn is_m3u(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"))
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// True when `path` has an extension of a console of the catalog (`systems.toml`, kind Console) and of no
/// computer: only then is a file known to be a read-only cartridge. A machine added by the user says nothing of the files
/// outside of its folder.
fn is_console_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(is_console_ext)
}

fn is_console_ext(ext: &str) -> bool {
    let systems = emu_library::catalog().official_for_extension(ext);
    !systems.is_empty()
        && systems
            .iter()
            .all(|i| i.kind == emu_library::SystemKind::Console)
}

pub(crate) fn has_zip_ext(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

pub(crate) fn has_7z_ext(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("7z"))
}

/// Extension of a floppy, a hard disk, a CD or a program of a computer. `.bin` alone is a cartridge.
fn is_disk_ext(ext: &str) -> bool {
    (ext != "bin" && emu_library::DISC_EXTENSIONS_8_0.contains(&ext))
        || emu_library::catalog()
            .official_for_extension(ext)
            .iter()
            .any(|s| s.disc || s.kind == emu_library::SystemKind::Computer)
}

/// Largest `.m3u` read, as in emu-runtime (which refuses a larger one).
const MAX_PLAYLIST_BYTES: u64 = 64 * 1024;

/// The entries of the `.m3u` at `path` as they are written, without their label. Empty when it cannot be read.
fn playlist_lines(path: &Path) -> Vec<String> {
    use std::io::Read as _;
    if !is_m3u(path) || !path.is_file() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    let read =
        std::fs::File::open(path).and_then(|f| f.take(MAX_PLAYLIST_BYTES).read_to_end(&mut bytes));
    if read.is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .map(|line| line.trim_start_matches('\u{feff}').trim())
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('|').next().unwrap_or_default().trim())
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether the `.m3u` at `path` lists a `.7z`. Only the end of each entry matters here: the runtime checks the paths.
pub(crate) fn playlist_lists_7z(path: &Path) -> bool {
    playlist_lines(path)
        .iter()
        .any(|entry| entry.to_ascii_lowercase().ends_with(".7z"))
}

/// The files listed by the `.m3u` at `path`, in order, as emu-runtime resolves them. `None`: a playlist it refuses (it
/// says why), or one with nothing in it.
pub(crate) fn playlist_files(path: &Path) -> Option<Vec<PathBuf>> {
    let too_large = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_PLAYLIST_BYTES);
    let folder = path.parent().unwrap_or(Path::new(""));
    let files: Option<Vec<PathBuf>> = playlist_lines(path)
        .into_iter()
        .map(|entry| {
            // Playlists made on Windows.
            let entry = PathBuf::from(if cfg!(windows) {
                entry
            } else {
                entry.replace('\\', "/")
            });
            let refused = |c| match c {
                Component::ParentDir => true,
                Component::Prefix(_) | Component::RootDir => !entry.is_absolute(),
                _ => false,
            };
            (!entry.components().any(refused)).then(|| folder.join(&entry))
        })
        .collect();
    files.filter(|f| !f.is_empty() && !too_large)
}

/// A `.7z` holding a computer cartridge and no floppy, tape nor program: handled like a console cartridge (ADR 0027).
fn is_computer_cartridge_archive(path: &Path) -> bool {
    if !has_7z_ext(path) {
        return false;
    }
    let extensions = crate::sevenz_names::extensions(path);
    let cartridge = |e: &String| emu_runtime::CARTRIDGE_EXTENSIONS.contains(&e.as_str());
    extensions.with_data.iter().any(cartridge)
        && !extensions
            .with_data
            .iter()
            .any(|e| !cartridge(e) && is_disk_ext(e))
}

/// §2.4 (design v2.1-identite-disques): a `.zip` whose retained entries (non-empty files) all have a console extension
/// is a console ROM archive. Only the header is read; an unreadable or empty archive is not.
///
/// A `.7z` is a cartridge unless it holds a disk: its file is extracted to a temporary folder, so an unknown extension
/// (a system absent from the catalog) costs nothing to the user's file, and the runtime says why an archive is
/// unreadable.
fn is_console_archive(path: &Path) -> bool {
    if has_7z_ext(path) {
        let extensions = crate::sevenz_names::extensions(path);
        return !extensions.with_data.iter().any(|e| is_disk_ext(e));
    }
    if !has_zip_ext(path) {
        return false;
    }
    let names = emu_runtime::archive_entry_names(path).unwrap_or_default();
    !names.is_empty() && names.iter().all(|n| is_console_file(Path::new(n)))
}

/// `direct` computer cores that declare `zip` (or read no `.7z`) but insert no floppy from the archive (« Drive A:
/// disc missing », checked with the real core): the archive is handed to them as a media set so the runtime extracts
/// the images. No `cores.toml` key says this yet, hence the local list. hatarib is left out on purpose: it reads zips itself
/// (Hatari), not checked with the real core, and the name of the modified floppy it writes to saves/ would change.
/// Working-copy cores (hatari, puae, vice) always get media sets; dosbox_pure reads zips (`media_direct`).
const NO_FLOPPY_FROM_ARCHIVE: &[&str] = &["cap32"];

fn is_known(prefs: &CorePreferences, id: &CoreId) -> bool {
    prefs
        .systems()
        .any(|(_, cores)| cores.iter().any(|c| c == id))
}

/// Name of a disk set: the library group name (without `(Disk N of M)`), else the first file's stem.
pub fn media_set_name(files: &[PathBuf]) -> String {
    let (groups, _) = emu_library::group_media(files);
    groups
        .into_iter()
        .find(|g| g.members.first() == files.first())
        .map(|g| g.name)
        .or_else(|| files.first().map(|f| stem(f)))
        .unwrap_or_default()
}

/// The rule of the cores examined by emu-rust for the official systems; [`plan_launch`] decides for the others, by their
/// machine.
///
/// Media policy rule: `working_copy` cores always get working copies; a core absent from the preferences gets
/// one as soon as a file is a floppy image (prudent default); everything else is `Direct`.
/// `File` for a single file of a `direct` core (1.0 behaviour, console zips included); `Media` for several disks, a
/// `.m3u`, any content of a `working_copy` core (hatari writes into its disks: the user's file must never be
/// handed over, even alone), or a `.zip` or `.7z` for a core of [`NO_FLOPPY_FROM_ARCHIVE`] (cap32: the runtime
/// extracts the images instead); `NoGame` without files.
pub fn content_spec(core_id: &str, content: &GameContent, prefs: &CorePreferences) -> ContentSpec {
    let files = match content {
        GameContent::NoGame => return ContentSpec::NoGame,
        GameContent::Files(f) if f.is_empty() => return ContentSpec::NoGame,
        GameContent::Files(f) => f,
        // The runtime names the snapshot after the identity's `save_name`; `name` is the folder's own name.
        GameContent::Folder { dir, start } => {
            return ContentSpec::Folder {
                dir: dir.clone(),
                name: dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                start: start.clone(),
            };
        }
    };
    if files.len() == 1 && is_computer_cartridge_archive(&files[0]) {
        return ContentSpec::File(files[0].clone());
    }
    let id = CoreId::new(core_id);
    let policy = match id.as_ref().map(|id| prefs.media_policy(id)) {
        Some(CoreMediaPolicy::WorkingCopy) => MediaPolicy::WorkingCopy,
        // Unknown core (renamed file, `--core /x/hatari-old.so`): it may write into its disks, so anything
        // that is not surely a console file (floppies, hard disks, `.m3u`, unknown extensions) gets a working
        // copy. An archive of console ROMs only is a cartridge too (§2.4). Cores known to the preferences keep their
        // explicit policy.
        _ if id.as_ref().is_none_or(|id| !is_known(prefs, id))
            && !files
                .iter()
                .all(|f| is_console_file(f) || is_console_archive(f)) =>
        {
            MediaPolicy::WorkingCopy
        }
        _ => MediaPolicy::Direct,
    };
    let mut rules = MediaRules::new(policy);
    if let Some(id) = &id {
        rules.media_direct = prefs.media_direct(id);
        rules.m3u_launch = m3u_launch(prefs, id);
    }
    if files.len() == 1 && is_m3u(&files[0]) {
        return ContentSpec::Media {
            set: MediaSet {
                name: stem(&files[0]),
                images: Vec::new(),
                playlist: Some(files[0].clone()),
                launch: None,
            },
            rules,
        };
    }
    let floppy_archive = files.len() == 1
        && (has_zip_ext(&files[0]) || has_7z_ext(&files[0]))
        && NO_FLOPPY_FROM_ARCHIVE.contains(&core_id);
    if files.len() == 1 && policy == MediaPolicy::Direct && !floppy_archive {
        return ContentSpec::File(files[0].clone());
    }
    ContentSpec::Media {
        set: MediaSet {
            name: media_set_name(files),
            images: files.clone(),
            playlist: None,
            launch: None,
        },
        rules,
    }
}

/// What decides how a game reaches its core.
pub(crate) struct PlanInput<'a> {
    pub core: &'a CoreId,
    /// Machine of the game; `None`: command line.
    pub system: Option<&'a SystemInfo>,
    pub info: Option<&'a CoreInfo>,
    pub content: &'a GameContent,
    /// Names of the disk images of the game, in the order the runtime prepares them; read beforehand by the caller.
    /// Empty: not a set of disks, or not read, when only the name of the game matters.
    pub disks: &'a [String],
    pub prefs: &'a CorePreferences,
    /// The one of `disks` to start; `None`: not asked yet.
    pub first_disk: Option<&'a FirstDisk>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LaunchPlan {
    Ready {
        spec: Box<ContentSpec>,
        /// `EmulatorOptions::private_content`.
        private_content: bool,
    },
    /// The core reads no playlist and swaps no disk: which one to start? The names of `PlanInput::disks`.
    AskDisk(Vec<String>),
}

impl LaunchPlan {
    /// The file of the player.
    fn in_place(file: &Path) -> Self {
        Self::Ready {
            spec: Box::new(ContentSpec::File(file.to_owned())),
            private_content: false,
        }
    }

    fn private_copy(file: &Path) -> Self {
        Self::Ready {
            spec: Box::new(ContentSpec::File(file.to_owned())),
            private_content: true,
        }
    }
}

/// What the core writes to in `spec` is a copy, never a file of the player. `private`: see [`LaunchPlan::Ready`].
pub(crate) fn plays_a_copy(spec: &ContentSpec, private: bool) -> bool {
    match spec {
        ContentSpec::File(_) => private,
        ContentSpec::Media { rules, .. } => rules.policy == MediaPolicy::WorkingCopy,
        _ => false,
    }
}

/// What an added computer takes out of an archive.
pub(crate) fn added_rules(system: &SystemInfo) -> AddedRules {
    let playlist = |e: &String| e == "m3u" || e == "m3u8";
    AddedRules {
        extensions: system
            .extensions
            .iter()
            .filter(|e| !playlist(e))
            .cloned()
            .collect(),
        disk_images: emu_library::DISK_IMAGE_EXTENSIONS
            .iter()
            .map(|e| (*e).to_owned())
            .collect(),
    }
}

/// The one plan of every launch the library did not plan itself, by the machine of the game (design v8.6 section 5.1). A
/// core that nobody examined never gets a file of the player that it could write to, but for the discs, the arcade games
/// and the game engines, which need what is beside. Reads no game: at most the list of names of an archive.
pub(crate) fn plan_launch(input: &PlanInput<'_>) -> LaunchPlan {
    let unchanged = || LaunchPlan::Ready {
        spec: Box::new(content_spec(
            input.core.as_str(),
            input.content,
            input.prefs,
        )),
        private_content: false,
    };
    let files = match input.content {
        GameContent::Files(files) if !files.is_empty() => files.as_slice(),
        _ => return unchanged(),
    };
    let first = files[0].as_path();
    let engine = input.info.is_some_and(CoreInfo::is_game_engine);
    if let Some(system) = input.system.filter(|s| s.is_custom()) {
        return if system.disc || system.is_arcade() {
            unchanged()
        } else if system.is_added_computer() {
            plan_copies(input, files, Some(system))
        } else if engine {
            LaunchPlan::in_place(first)
        } else {
            LaunchPlan::private_copy(first)
        };
    }
    if input.prefs.is_examined(input.core) {
        return unchanged();
    }
    let alone = files.len() == 1;
    if engine || (alone && is_disc_file(first)) {
        return LaunchPlan::in_place(first);
    }
    let copies = match input.system {
        // Whole: a DOS core opens it itself.
        Some(system) if system.id == "dos" && alone && has_zip_ext(first) => false,
        Some(system) if system.kind == SystemKind::Computer => {
            !(alone && is_computer_cartridge_archive(first))
        }
        Some(_) => false,
        None if alone && plays_arcade(input.core) => return LaunchPlan::in_place(first),
        None => !alone || is_m3u(first) || holds_disks(first),
    };
    if copies {
        plan_copies(input, files, None)
    } else {
        LaunchPlan::private_copy(first)
    }
}

/// Working copies of every disk. `added`: the added computer; one official or unknown keeps the rules of its archives.
fn plan_copies(input: &PlanInput<'_>, files: &[PathBuf], added: Option<&SystemInfo>) -> LaunchPlan {
    let mut rules = MediaRules::new(MediaPolicy::WorkingCopy);
    rules.m3u_launch = m3u_launch(input.prefs, input.core);
    rules.second_drive = crate::computer::drives::second_drive(input.core.as_str());
    let playlist = files.len() == 1 && is_m3u(&files[0]);
    if let Some(system) = added {
        rules.added = Some(added_rules(system));
        let change = disc_change(input.prefs, input.core, input.info);
        (rules.multi_disc, rules.one_name) = match (input.first_disk, change, input.disks) {
            (Some(disk), _, _) => (MultiDisc::One { index: disk.index }, disk.name.clone()),
            (None, _, []) | (None, DiscChange::Playlist, _) => (MultiDisc::Playlist, None),
            (None, DiscChange::DiskControl, [_]) if !playlist => (MultiDisc::Playlist, None),
            // The core may count more disks than its `.info` lets see here.
            (None, _, [only]) => (MultiDisc::One { index: 0 }, Some(only.clone())),
            (None, DiscChange::DiskControl, _) => (MultiDisc::DiskControl, None),
            (None, DiscChange::AskAtLaunch, _) => return LaunchPlan::AskDisk(input.disks.to_vec()),
        };
    }
    let set = if playlist {
        MediaSet {
            name: stem(&files[0]),
            images: Vec::new(),
            playlist: Some(files[0].clone()),
            launch: None,
        }
    } else {
        MediaSet {
            name: media_set_name(files),
            images: files.to_vec(),
            playlist: None,
            launch: None,
        }
    };
    LaunchPlan::Ready {
        spec: Box::new(ContentSpec::Media { set, rules }),
        private_content: false,
    }
}

/// A CD, never copied: too large, and its tracks are beside its sheet.
fn is_disc_file(path: &Path) -> bool {
    ["cue", "chd", "iso"]
        .iter()
        .any(|x| path.extension().is_some_and(|e| e.eq_ignore_ascii_case(x)))
}

/// A core whose arcade list emu-rust knows, or one of the arcade machine.
fn plays_arcade(core: &CoreId) -> bool {
    let of_the_machine = |m: &emu_library::CustomSystem| m.cores.iter().any(|c| c == core.as_str());
    emu_library::arcade_source(core.as_str()).is_some()
        || emu_library::catalog()
            .custom(ARCADE_ID)
            .is_some_and(of_the_machine)
}

/// A disk, a tape or a program of a computer, or an archive with one.
fn holds_disks(path: &Path) -> bool {
    if has_7z_ext(path) {
        return !is_computer_cartridge_archive(path) && !is_console_archive(path);
    }
    let disk = |name: &Path| {
        let ext = name.extension().map(|e| e.to_string_lossy().to_lowercase());
        ext.is_some_and(|e| is_disk_ext(&e))
    };
    if has_zip_ext(path) {
        let names = emu_runtime::archive_entry_names(path).unwrap_or_default();
        return names.iter().any(|n| disk(Path::new(n)));
    }
    disk(path)
}

/// Why a disc game is not launched (design v6.0 §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LaunchRefusal {
    /// A CD image inside a `.zip` or `.7z` that was not extracted: the scan recorded no CD in it, or it holds none any
    /// more. Consoles and machines added by the user alike.
    ArchivedDisc,
    /// The disc header names an other known system than the game's (a PlayStation disc under `3do/`): the core
    /// would stay on its start screen without an error (7.0, design §3.5; produced by PU1).
    ForeignDisc,
    /// A `.7z` of the arcade machine, for a core that is not known to read them.
    Arcade7z,
}

impl LaunchRefusal {
    /// User-facing message.
    pub fn message(self) -> Tr {
        match self {
            LaunchRefusal::ArchivedDisc => Tr::new(
                "Les CD ne se lisent pas dans une archive : décompressez-la ou convertissez le CD en CHD.",
                "CDs cannot be read from an archive: extract it or convert the CD to CHD.",
            ),
            LaunchRefusal::ForeignDisc => Tr::new(
                "Ce disque appartient à un autre système que celui du jeu : rangez-le dans le bon dossier de roms.",
                "This disc belongs to a different system than the game: move it to the right ROM folder.",
            ),
            LaunchRefusal::Arcade7z => arcade_text::NO_7Z,
        }
    }
}

/// Content of a game of a `disc = true` system (design v6.0 §2.1, GU1): one disc ⇒ `ContentSpec::File` (cue, chd,
/// iso or the user's `.m3u`, handed over in place); several (`Game::media`) ⇒ `ContentSpec::Media` with the
/// core's `MediaRules` (`Direct`, `media_direct` = cue / chd / iso: `.m3u` of absolute paths generated in the
/// private temporary folder, nothing copied); an archive ⇒ `ContentSpec::ArchivedDisc` with its CD once `extracted`
/// (design v8.1 §9.3.7), else [`LaunchRefusal::ArchivedDisc`].
pub(crate) fn plan_disc_launch(
    game: &emu_library::Game,
    extracted: Option<&ExtractedDisc>,
    core: &CoreId,
    prefs: &CorePreferences,
) -> Result<ContentSpec, LaunchRefusal> {
    if let Some(disc) = extracted {
        if is_foreign(disc.content(), &game.system) {
            return Err(LaunchRefusal::ForeignDisc);
        }
        return Ok(ContentSpec::ArchivedDisc {
            archive: game.path.clone(),
            disc: disc.clone(),
        });
    }
    if game.entry.is_some() || has_zip_ext(&game.path) || has_7z_ext(&game.path) {
        return Err(LaunchRefusal::ArchivedDisc);
    }
    let first = if is_m3u(&game.path) {
        game.media.first()
    } else {
        Some(&game.path)
    };
    if first.is_some_and(|f| is_foreign(f, &game.system)) {
        return Err(LaunchRefusal::ForeignDisc);
    }
    // A `.m3u` game keeps the user's playlist as its single content (`media` lists its discs).
    if game.media.len() < 2 || is_m3u(&game.path) {
        return Ok(ContentSpec::File(game.path.clone()));
    }
    // Discs are never copied: `Direct` whatever the core's default policy.
    let mut rules = MediaRules::new(MediaPolicy::Direct);
    rules.media_direct = prefs.media_direct(core);
    rules.m3u_launch = m3u_launch(prefs, core);
    rules.multi_disc = multi_disc(prefs, core);
    Ok(ContentSpec::Media {
        set: MediaSet {
            name: media_set_name(&game.media),
            images: game.media.clone(),
            playlist: None,
            launch: None,
        },
        rules,
    })
}

/// Content of a game of the arcade machine (design v8.5 section 8): its archive where it is, never opened. The core looks
/// for the BIOS and the parent of the game next to it. A `.7z` goes only to a core whose `.info` lists `7z`; without
/// an `.info`, to one known to read them.
pub(crate) fn plan_arcade_launch(
    archive: &Path,
    core: &CoreId,
    info: Option<&CoreInfo>,
) -> Result<ContentSpec, LaunchRefusal> {
    let reads_7z = || match info {
        Some(info) => info.extensions.iter().any(|e| e == "7z"),
        None => emu_library::arcade_source(core.as_str()).is_some_and(|s| s.reads_7z),
    };
    if has_7z_ext(archive) && !reads_7z() {
        return Err(LaunchRefusal::Arcade7z);
    }
    Ok(ContentSpec::File(archive.to_owned()))
}

/// Whether the library planned to hand over an archive as it is ([`plan_arcade_launch`]).
pub(crate) fn is_archive_in_place(spec: Option<&ContentSpec>) -> bool {
    matches!(spec, Some(ContentSpec::File(file)) if has_zip_ext(file) || has_7z_ext(file))
}

/// `spec` with the file of the game in the library instead of the discs, when these start with another one (the disc
/// chosen at the launch): the identity, hence the saves and the options, comes from the first file of a set and has to
/// be the same whatever the disc. `None`: `spec` already names the game. Always `None` when `database` (library key) is
/// not a machine with CDs added by the user: the games of the official systems keep their identity.
pub(crate) fn spec_naming_the_game(
    database: Option<&str>,
    spec: Option<&ContentSpec>,
    content: &GameContent,
) -> Option<ContentSpec> {
    let system = emu_library::systems()
        .iter()
        .find(|s| Some(s.core_key()) == database);
    if !system.is_some_and(is_added_disc_machine) {
        return None;
    }
    let (Some(ContentSpec::Media { set, rules }), Some(game)) = (spec, content.first()) else {
        return None;
    };
    if set.playlist.is_some() || set.images.first().is_none_or(|i| i == game) {
        return None;
    }
    Some(ContentSpec::Media {
        set: MediaSet {
            images: vec![game.to_owned()],
            ..set.clone()
        },
        rules: rules.clone(),
    })
}

/// How a core goes from one disc of a game to the next, on a machine with CDs added by the user (design v8.4 section 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiscChange {
    /// It reads a `.m3u`.
    Playlist,
    /// It gets the discs through its disk control interface.
    DiskControl,
    /// It cannot: the player says which disc to start.
    AskAtLaunch,
}

/// `info`: `None` when the core has no `.info` file; nothing but `cores.toml` then says that it changes discs.
pub(crate) fn disc_change(
    prefs: &CorePreferences,
    core: &CoreId,
    info: Option<&CoreInfo>,
) -> DiscChange {
    if prefs.multi_disc(core) == MultiDiscPref::DiskControl {
        DiscChange::DiskControl
    } else if info.is_some_and(|i| i.disk_control == Some(false)) {
        // Even with a playlist, the player would stay on the first disc.
        DiscChange::AskAtLaunch
    } else if info.is_some_and(|i| i.extensions.iter().any(|e| e == "m3u")) {
        DiscChange::Playlist
    } else if info.is_some_and(|i| i.disk_control == Some(true)) {
        DiscChange::DiskControl
    } else {
        DiscChange::AskAtLaunch
    }
}

/// [`plan_disc_launch`] for a machine with CDs added by the user: how the discs reach the core depends on its
/// [`DiscChange`]. The user's `.m3u` is given as it is to a core that reads one, and replaced by its discs for the
/// others; with an archive in it, it is refused to all of them.
pub(crate) fn plan_added_disc_launch(
    game: &emu_library::Game,
    extracted: Option<&ExtractedDisc>,
    core: &CoreId,
    prefs: &CorePreferences,
    info: Option<&CoreInfo>,
) -> Result<ContentSpec, LaunchRefusal> {
    let spec = plan_disc_launch(game, extracted, core, prefs)?;
    let change = disc_change(prefs, core, info);
    let playlist = is_m3u(&game.path);
    if playlist && game.media.iter().any(|d| has_zip_ext(d) || has_7z_ext(d)) {
        return Err(LaunchRefusal::ArchivedDisc);
    }
    let one_file = match &spec {
        ContentSpec::File(_) => !playlist || change == DiscChange::Playlist,
        ContentSpec::Media { .. } => false,
        _ => true,
    };
    if one_file || game.media.is_empty() {
        return Ok(spec);
    }
    let mut rules = MediaRules::new(MediaPolicy::Direct);
    rules.media_direct = prefs.media_direct(core);
    rules.m3u_launch = m3u_launch(prefs, core);
    if change == DiscChange::DiskControl {
        rules.multi_disc = MultiDisc::DiskControl;
    }
    Ok(ContentSpec::Media {
        set: MediaSet {
            // The saves of a playlist have its name, whatever is made of it.
            name: if playlist {
                stem(&game.path)
            } else {
                media_set_name(&game.media)
            },
            images: game.media.clone(),
            playlist: None,
            launch: None,
        },
        rules,
    })
}

/// The header of the first disc of a game names a known format that belongs to an other system than `system`. An
/// unreadable or unknown header never refuses (and a `.chd` is never read).
fn is_foreign(first: &Path, system: &str) -> bool {
    let info = emu_library::disc_info(first).ok().flatten();
    info.is_some_and(|i| i.format.system_id() != system)
}

/// `cores.toml` `multi_disc` of a core as the runtime takes it.
pub(crate) fn multi_disc(prefs: &CorePreferences, id: &CoreId) -> MultiDisc {
    match prefs.multi_disc(id) {
        MultiDiscPref::Playlist => MultiDisc::Playlist,
        MultiDiscPref::DiskControl => MultiDisc::DiskControl,
    }
}

/// `cores.toml` `m3u_launch` of a core as the runtime takes it (`None` without the key).
pub(crate) fn m3u_launch(prefs: &CorePreferences, id: &CoreId) -> M3uLaunch {
    match prefs.m3u_launch(id) {
        Some(M3uLaunchPref::Command) => M3uLaunch::Command,
        Some(M3uLaunchPref::Program) => M3uLaunch::Program,
        None => M3uLaunch::None,
    }
}

/// `cores.toml` `save_scope` of a core (`Core` for an unknown core).
pub(crate) fn save_scope(prefs: &CorePreferences, core_id: &str) -> SaveScope {
    match CoreId::new(core_id).map(|id| prefs.save_scope(&id)) {
        Some(SaveScopePref::Game) => SaveScope::Game,
        _ => SaveScope::Core,
    }
}

/// Puts the launch text of a game (`[media] launch`, or `--launch`) into its content (design v5.0 §2.1-§2.2). The
/// text must have passed `computer::eightbit::validate_launch` for `kind`. A single file of a `direct` core becomes
/// a one-image set (the runtime then generates the `.m3u` carrying the command). VICE matches the program name
/// against the lower-case PETSCII directory as read from the host, so a `Program` text is lower-cased (an
/// upper-case `INTRO` gives `?FILE NOT FOUND` on the real core). Blank text, no content or a game folder:
/// unchanged.
pub(crate) fn with_launch(
    spec: ContentSpec,
    text: Option<&str>,
    kind: M3uLaunch,
    rules_for_file: impl FnOnce() -> MediaRules,
) -> ContentSpec {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return spec;
    };
    let text = if kind == M3uLaunch::Program {
        text.to_ascii_lowercase()
    } else {
        text.to_owned()
    };
    match spec {
        ContentSpec::Media { mut set, rules } => {
            set.launch = Some(text);
            ContentSpec::Media { set, rules }
        }
        ContentSpec::File(file) => {
            let files = vec![file];
            ContentSpec::Media {
                set: MediaSet {
                    name: media_set_name(&files),
                    images: files,
                    playlist: None,
                    launch: Some(text),
                },
                rules: rules_for_file(),
            }
        }
        other => other,
    }
}

/// Rules of a single file of a `direct` core turned into a set by [`with_launch`].
pub(crate) fn direct_rules(prefs: &CorePreferences, core_id: &str) -> MediaRules {
    let mut rules = MediaRules::new(MediaPolicy::Direct);
    if let Some(id) = CoreId::new(core_id) {
        rules.media_direct = prefs.media_direct(&id);
        rules.m3u_launch = m3u_launch(prefs, &id);
    }
    rules
}

/// Key of the game's options file (design v2.1-identite-disques §3.2): `GameIdentity::save_name`, the same name as
/// its SRAM, states and working copies.
pub(crate) fn game_key(identity: &GameIdentity) -> &str {
    &identity.save_name
}

/// Marker `<saves>/<core>/<save_name>.no-adopt`: written by « Réinitialiser les sauvegardes » for a core of a
/// `save_family`, it keeps `adopt_memory_card` from bringing back another core's card for this game and core.
pub(crate) fn no_adopt_marker(saves_dir: &Path, core: &CoreId, save_name: &str) -> PathBuf {
    saves_dir
        .join(core.as_str())
        .join(format!("{save_name}.no-adopt"))
}

/// Memory card of a game for a core of a `save_family` (design v7.0 §2.3): when `<saves>/<core>/<save_name>.srm`
/// does not exist, the newest card of another core of the family is copied (never overwritten). Returns the
/// source core for the OSD. Called before the core is loaded; an error is logged and the game starts without.
pub(crate) fn adopt_memory_card(
    prefs: &CorePreferences,
    core: &CoreId,
    saves_dir: &Path,
    save_name: &str,
) -> Option<String> {
    let family = prefs.save_family(core)?;
    if no_adopt_marker(saves_dir, core, save_name).exists() {
        return None;
    }
    let cores: Vec<String> = prefs
        .save_family_cores(&family)
        .iter()
        .map(|c| c.as_str().to_owned())
        .collect();
    let save_rel = PathBuf::from(format!("{save_name}.srm"));
    match emu_runtime::adopt_family_save(saves_dir, core.as_str(), &cores, &save_rel) {
        Ok(source) => {
            if let Some(source) = &source {
                tracing::info!("memory card of {save_name} taken from {source}");
            }
            source
        }
        Err(e) => {
            tracing::warn!(
                "memory card not carried over: {}",
                crate::ui::text::runtime_detail(&e)
            );
            None
        }
    }
}

/// Whether the savestates of `core` hold the paths of its floppies, where it writes once a state is loaded (ADR 0027:
/// puae and hatari): a core of the Amiga or the Atari ST that is given working copies.
pub(crate) fn keeps_disk_paths(prefs: &CorePreferences, core: &CoreId) -> bool {
    prefs.media_policy(core) == CoreMediaPolicy::WorkingCopy
        && ["amiga", "atarist"].iter().any(|id| {
            emu_library::system(id).is_some_and(|s| prefs.for_system(s.core_key()).contains(core))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> GameContent {
        GameContent::Files(names.iter().map(PathBuf::from).collect())
    }

    /// Mega CD (2.1): discs go to genesis_plus_gx in place, never as a media set (no copy, no extraction).
    #[test]
    fn mega_cd_discs_are_loaded_in_place() {
        let prefs = CorePreferences::builtin();
        for name in ["/g/Dune (Europe).cue", "/g/Dune.chd", "/g/Dune.iso"] {
            assert_eq!(
                content_spec("genesis_plus_gx", &files(&[name]), &prefs),
                ContentSpec::File(PathBuf::from(name)),
                "{name}"
            );
        }
    }

    #[test]
    fn only_the_cores_of_the_amiga_and_the_atari_st_keep_the_paths_of_their_floppies() {
        let prefs = CorePreferences::builtin();
        let keeps = |core: &str| keeps_disk_paths(&prefs, &CoreId::new(core).unwrap());
        for core in ["puae", "puae2021", "hatari"] {
            assert!(keeps(core), "{core}");
        }
        // `hatarib` gets the files of the player, never a copy.
        for core in [
            "hatarib",
            "vice_x64",
            "cap32",
            "dosbox_pure",
            "snes9x",
            "other",
        ] {
            assert!(!keeps(core), "{core}");
        }
    }

    #[test]
    fn puae_hands_ipf_and_lha_over_in_place() {
        let prefs = CorePreferences::builtin();
        match content_spec("puae", &files(&["/g/Zool.adf", "/g/Zool 2.adf"]), &prefs) {
            ContentSpec::Media { rules, .. } => {
                assert_eq!(rules.policy, MediaPolicy::WorkingCopy);
                assert_eq!(rules.media_direct, ["ipf", "lha"]);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn hatari_always_gets_working_copies() {
        let prefs = CorePreferences::builtin();
        match content_spec("hatari", &files(&["/g/Nova.st"]), &prefs) {
            ContentSpec::Media { set, rules } => {
                assert_eq!(rules.policy, MediaPolicy::WorkingCopy);
                assert_eq!(set.name, "Nova");
                assert_eq!(set.images, vec![PathBuf::from("/g/Nova.st")]);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unknown_cores_get_working_copies_for_floppies_only() {
        let prefs = CorePreferences::builtin();
        for name in ["hatari-old", "../x"] {
            match content_spec(name, &files(&["/g/Nova.st"]), &prefs) {
                ContentSpec::Media { rules, .. } => {
                    assert_eq!(rules.policy, MediaPolicy::WorkingCopy)
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(
            content_spec("mystery", &files(&["/g/a.sfc"]), &prefs),
            ContentSpec::File(PathBuf::from("/g/a.sfc"))
        );
        assert_eq!(
            content_spec("mystery", &files(&["/g/a.md"]), &prefs),
            ContentSpec::File(PathBuf::from("/g/a.md"))
        );
        match content_spec("hatari-old", &files(&["/g/x.m3u"]), &prefs) {
            ContentSpec::Media { rules, .. } => assert_eq!(rules.policy, MediaPolicy::WorkingCopy),
            other => panic!("{other:?}"),
        }
        for f in ["a.ide", "a.vhd", "a.gem", "a.hdf", "a.unknown"] {
            match content_spec("hatari-old", &files(&[f]), &prefs) {
                ContentSpec::Media { rules, .. } => {
                    assert_eq!(rules.policy, MediaPolicy::WorkingCopy, "{f}");
                }
                other => panic!("{other:?}"),
            }
        }
        // Known direct core: explicit policy kept.
        assert_eq!(
            content_spec("hatarib", &files(&["/g/Nova.st"]), &prefs),
            ContentSpec::File(PathBuf::from("/g/Nova.st"))
        );
    }

    /// Else the core saves the same disk from its two drives.
    #[test]
    fn a_core_with_two_drives_says_which_one_its_menu_changes() {
        let prefs = CorePreferences::builtin();
        for (core, option) in [("px68k", Some("px68k_disk_drive")), ("acme", None)] {
            let plan = plan_launch(&PlanInput {
                core: &CoreId::new(core).unwrap(),
                system: None,
                info: None,
                content: &files(&["/g/Game.m3u"]),
                disks: &[],
                prefs: &prefs,
                first_disk: None,
            });
            let LaunchPlan::Ready { spec, .. } = plan else {
                panic!("{core}");
            };
            let ContentSpec::Media { rules, .. } = *spec else {
                panic!("{core}");
            };
            let said = rules.second_drive.map(|d| d.option);
            assert_eq!(said.as_deref(), option);
        }
    }

    /// The lines of the table of design v8.6 section 5.1 that no machine added by the user is about.
    #[test]
    fn a_core_that_nobody_examined_never_gets_a_file_it_could_damage() {
        let dir = crate::test_dir::TestDir::new();
        let zip = |name: &str, entry: &str| {
            let path = dir.path().join(name);
            write_zip(&path, &[(entry, b"x")]);
            path.to_str().unwrap().to_owned()
        };
        let (disk_zip, rom_zip) = (zip("Disk.zip", "a.dsk"), zip("Rom.zip", "a.sfc"));
        let prefs = CorePreferences::builtin();
        let engine = "display_name = \"X\"\ncategories = \"Game engine\"\n";
        let plan = |core: &str, system: Option<&str>, names: &[&str], info: Option<&str>| {
            let core = CoreId::new(core).unwrap();
            let info = info.map(|t| emu_assets::cores::parse_info(core.clone(), t).unwrap());
            plan_launch(&PlanInput {
                core: &core,
                system: system.map(|id| emu_library::system(id).unwrap()),
                info: info.as_ref(),
                content: &files(names),
                disks: &[],
                prefs: &prefs,
                first_disk: None,
            })
        };
        let in_place = |f: &str| LaunchPlan::in_place(Path::new(f));
        let copied = |f: &str| LaunchPlan::private_copy(Path::new(f));
        let disks = |plan: LaunchPlan| match plan {
            LaunchPlan::Ready {
                spec,
                private_content: false,
            } => matches!(
                *spec,
                ContentSpec::Media { rules, .. }
                    if rules.policy == MediaPolicy::WorkingCopy && rules.added.is_none()
            ),
            _ => false,
        };
        for system in [None, Some("snes")] {
            for disc in ["/g/a.cue", "/g/a.CHD", "/g/a.iso"] {
                assert_eq!(plan("acme", system, &[disc], None), in_place(disc));
            }
            let wad = plan("acme", system, &["/g/doom.wad"], Some(engine));
            assert_eq!(wad, in_place("/g/doom.wad"));
            assert_eq!(
                plan("acme", system, &["/g/a.sfc"], None),
                copied("/g/a.sfc")
            );
        }
        assert_eq!(plan("acme", None, &[&rom_zip], None), copied(&rom_zip));
        assert!(disks(plan("acme", None, &[&disk_zip], None)));
        assert!(disks(plan("acme", None, &["/g/a.dsk"], None)));
        assert!(disks(plan("acme", None, &["/g/a.m3u"], None)));
        // Two files of a console: a set, never the first one in place.
        assert!(disks(plan("acme", None, &["/g/a.sfc", "/g/b.sfc"], None)));
        assert_eq!(
            plan("mame2003_plus", None, &["/g/mslug.zip"], None),
            in_place("/g/mslug.zip")
        );

        assert!(disks(plan("acme", Some("atarist"), &["/g/a.st"], None)));
        assert_eq!(
            plan("acme", Some("dos"), &["/g/keen.zip"], None),
            copied("/g/keen.zip")
        );
        // Examined: as before.
        for (core, name) in [("snes9x", "/g/a.sfc"), ("hatarib", "/g/Nova.st")] {
            assert_eq!(plan(core, None, &[name], None), in_place(name));
        }
    }

    #[test]
    fn consoles_keep_the_1_0_path() {
        let prefs = CorePreferences::builtin();
        assert_eq!(
            content_spec("snes9x", &files(&["/g/a.sfc"]), &prefs),
            ContentSpec::File(PathBuf::from("/g/a.sfc"))
        );
        assert_eq!(
            content_spec("hatari", &GameContent::NoGame, &prefs),
            ContentSpec::NoGame
        );
        assert_eq!(
            content_spec("hatari", &files(&[]), &prefs),
            ContentSpec::NoGame
        );
    }

    #[test]
    fn disk_sets_and_playlists() {
        let prefs = CorePreferences::builtin();
        let set = files(&[
            "/g/Game (1990)(Pub)(Disk 1 of 2).st",
            "/g/Game (1990)(Pub)(Disk 2 of 2).st",
        ]);
        match content_spec("hatarib", &set, &prefs) {
            ContentSpec::Media { set, rules } => {
                assert_eq!(rules.policy, MediaPolicy::Direct);
                assert_eq!(set.name, "Game (1990)(Pub)");
                assert_eq!(set.images.len(), 2);
            }
            other => panic!("{other:?}"),
        }
        match content_spec("hatari", &files(&["/g/Jeu.m3u8"]), &prefs) {
            ContentSpec::Media { set, .. } => {
                assert_eq!(set.playlist, Some(PathBuf::from("/g/Jeu.m3u8")));
            }
            other => panic!("{other:?}"),
        }
        match content_spec("hatari", &files(&["/g/Jeu.M3U"]), &prefs) {
            ContentSpec::Media { set, .. } => {
                assert_eq!(set.playlist, Some(PathBuf::from("/g/Jeu.M3U")));
                assert_eq!(set.name, "Jeu");
            }
            other => panic!("{other:?}"),
        }
        // Unrelated files: named after the first one.
        assert_eq!(
            media_set_name(&[PathBuf::from("/a/x.st"), PathBuf::from("/a/y.st")]),
            "x"
        );
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        use std::io::Write;
        let mut writer = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, data) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    fn policy_of(spec: &ContentSpec) -> Option<MediaPolicy> {
        match spec {
            ContentSpec::Media { rules, .. } => Some(rules.policy),
            _ => None,
        }
    }

    /// §2.4: unknown core + zip of console ROMs ⇒ 1.0 path; floppies, mixed, unknown or unreadable ⇒ copy.
    #[test]
    fn unknown_core_zip_is_inspected() {
        let prefs = CorePreferences::builtin();
        let dir = tempfile::tempdir().unwrap();
        let zip = |name: &str, entries: &[(&str, &[u8])]| {
            let path = dir.path().join(name);
            write_zip(&path, entries);
            path
        };
        let snes = zip("snes.zip", &[("Game.sfc", b"rom"), ("empty.txt", b"")]);
        assert_eq!(
            content_spec("mystery", &GameContent::Files(vec![snes.clone()]), &prefs),
            ContentSpec::File(snes)
        );
        let st = zip("st.zip", &[("disk1.st", b"disk")]);
        let mixed = zip("mixed.zip", &[("Game.sfc", b"rom"), ("disk1.st", b"disk")]);
        let unknown = zip("unknown.zip", &[("readme.xyz", b"x")]);
        let empty = zip("empty.zip", &[]);
        let broken = dir.path().join("broken.zip");
        std::fs::write(&broken, b"not a zip").unwrap();
        for path in [st, mixed, unknown, empty, broken] {
            let spec = content_spec("mystery", &GameContent::Files(vec![path.clone()]), &prefs);
            assert_eq!(
                policy_of(&spec),
                Some(MediaPolicy::WorkingCopy),
                "{}",
                path.display()
            );
        }
        // A known core never needs the inspection: its explicit policy decides.
        let st = dir.path().join("st.zip");
        assert_eq!(
            policy_of(&content_spec(
                "hatari",
                &GameContent::Files(vec![st]),
                &prefs
            )),
            Some(MediaPolicy::WorkingCopy)
        );
    }

    /// The rule of [`unknown_core_zip_is_inspected`], for a `.7z`.
    #[test]
    fn unknown_core_7z_is_inspected() {
        let dir = crate::test_dir::TestDir::new();
        let prefs = CorePreferences::builtin();
        let direct = |name: &str, files: &[(&str, &[u8])]| {
            let path = dir.path().join(name);
            crate::test_archive::write_7z(&path, files);
            matches!(
                content_spec("mystery", &GameContent::Files(vec![path]), &prefs),
                ContentSpec::File(_)
            )
        };
        assert!(direct(
            "snes.7z",
            &[("d/Game.sfc", b"rom"), ("empty.txt", b"")]
        ));
        assert!(!direct("st.7z", &[("disk1.st", b"disk")]));
        assert!(!direct(
            "mixed.7z",
            &[("Game.sfc", b"rom"), ("disk1.st", b"disk")]
        ));
        // A system absent from the catalog: still a cartridge, extracted like the others.
        assert!(direct("lynx.7z", &[("California Games.lnx", b"rom")]));
        assert!(!direct("cd.7z", &[("a.cue", b"cue"), ("a.bin", b"track")]));
        // Neither is a disk: the extraction says what is wrong.
        assert!(direct("empty.7z", &[("Game.sfc", b"")]));
        let broken = dir.path().join("broken.7z");
        std::fs::write(&broken, b"not a 7z").unwrap();
        assert!(matches!(
            content_spec("mystery", &GameContent::Files(vec![broken]), &prefs),
            ContentSpec::File(_)
        ));
    }

    #[test]
    fn cap32_receives_every_floppy_of_a_7z() {
        let prefs = CorePreferences::builtin();
        let dir = crate::test_dir::TestDir::new();
        let path = dir.path().join("Two.7z");
        crate::test_archive::write_7z(
            &path,
            &[("Two (Disk 1).dsk", b"a"), ("Two (Disk 2).dsk", b"b")],
        );
        match content_spec("cap32", &GameContent::Files(vec![path.clone()]), &prefs) {
            ContentSpec::Media { set, rules } => {
                assert_eq!(set.images, vec![path]);
                assert_eq!(rules.policy, MediaPolicy::Direct);
            }
            other => panic!("{other:?}"),
        }
    }

    /// Like a console cartridge (ADR 0027): the file of a computer cartridge is extracted for the game only.
    #[test]
    fn a_computer_cartridge_in_a_7z_is_a_file() {
        let prefs = CorePreferences::builtin();
        let dir = crate::test_dir::TestDir::new();
        let file = |core: &str, name: &str, files: &[(&str, &[u8])]| {
            let path = dir.path().join(name);
            crate::test_archive::write_7z(&path, files);
            matches!(
                content_spec(core, &GameContent::Files(vec![path]), &prefs),
                ContentSpec::File(_)
            )
        };
        assert!(file("vice_x64", "crt.7z", &[("Game.CRT", b"cart")]));
        assert!(file(
            "vice_x64sc",
            "readme.7z",
            &[("Game.crt", b"c"), ("a.txt", b"x")]
        ));
        assert!(file("cap32", "cpr.7z", &[("Game.cpr", b"cart")]));
        assert!(file("fmsx", "msx.7z", &[("Game.rom", b"cart")]));
        assert!(file("bluemsx", "mx2.7z", &[("Game.mx2", b"cart")]));
        assert!(!file("vice_x64", "d64.7z", &[("Game.d64", b"disk")]));
        assert!(!file("vice_x64", "prg.7z", &[("Game.prg", b"prg")]));
        assert!(!file(
            "vice_x64",
            "both.7z",
            &[("a.crt", b"c"), ("b.d64", b"d")]
        ));
        assert!(!file("hatari", "st.7z", &[("Game.st", b"disk")]));
    }

    #[test]
    fn a_playlist_that_lists_a_7z_is_seen() {
        let dir = crate::test_dir::TestDir::new();
        let lists = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            playlist_lists_7z(&path)
        };
        assert!(lists("a.m3u", "a.st\n sub\\b.7Z |Disk 2\r\n"));
        assert!(lists("bom.m3u8", "\u{feff}a.7z"));
        assert!(!lists("b.m3u", "# a.7z\na.zip|b.7z\n"));
        assert!(!lists("c.txt", "a.7z"));
        assert!(!playlist_lists_7z(&dir.path().join("missing.m3u")));
    }

    /// Essai CPC 5.0: a zip of floppies for cap32 is a media set (the runtime extracts the images); hatarib,
    /// console and dosbox_pure zips are unchanged.
    #[test]
    fn cap32_zip_is_a_media_set() {
        let prefs = CorePreferences::builtin();
        let dir = tempfile::tempdir().unwrap();
        let cpc = dir.path().join("Sorcery.zip");
        write_zip(&cpc, &[("Sorcery.dsk", b"disk")]);
        let two = dir.path().join("Two.zip");
        write_zip(
            &two,
            &[("Two (Disk 1).dsk", b"a"), ("Two (Disk 2).dsk", b"b")],
        );
        for (core, zip) in [("cap32", &cpc), ("cap32", &two)] {
            match content_spec(core, &GameContent::Files(vec![zip.clone()]), &prefs) {
                ContentSpec::Media { set, rules } => {
                    assert_eq!(set.images, vec![zip.clone()], "{core}");
                    assert_eq!(rules.policy, MediaPolicy::Direct, "{core}");
                }
                other => panic!("{core}: {other:?}"),
            }
        }
        // Upper-case extension too.
        let upper = dir.path().join("UPPER.ZIP");
        write_zip(&upper, &[("A.DSK", b"disk")]);
        assert!(matches!(
            content_spec("cap32", &GameContent::Files(vec![upper]), &prefs),
            ContentSpec::Media { .. }
        ));
        // hatarib reads zips itself (not checked with the real core): 1.0 path kept.
        assert_eq!(
            content_spec("hatarib", &GameContent::Files(vec![cpc.clone()]), &prefs),
            ContentSpec::File(cpc.clone())
        );
        // Working-copy computer cores were already sets.
        for core in ["puae", "puae2021", "hatari", "vice_x64", "vice_x64sc"] {
            assert_eq!(
                policy_of(&content_spec(
                    core,
                    &GameContent::Files(vec![cpc.clone()]),
                    &prefs
                )),
                Some(MediaPolicy::WorkingCopy),
                "{core}"
            );
        }
        // Console: the archive itself (the core reads zips).
        let snes = dir.path().join("Game.zip");
        write_zip(&snes, &[("Game.sfc", b"rom")]);
        assert_eq!(
            content_spec("snes9x", &GameContent::Files(vec![snes.clone()]), &prefs),
            ContentSpec::File(snes.clone())
        );
        assert_eq!(
            content_spec(
                "genesis_plus_gx",
                &GameContent::Files(vec![snes.clone()]),
                &prefs
            ),
            ContentSpec::File(snes)
        );
        // dosbox_pure reads its zips (`media_direct`: handed over in place by the runtime): unchanged.
        let dos = dir.path().join("Doom.zip");
        write_zip(&dos, &[("DOOM.EXE", b"mz")]);
        match content_spec(
            "dosbox_pure",
            &GameContent::Files(vec![dos.clone()]),
            &prefs,
        ) {
            ContentSpec::Media { set, rules } => {
                assert_eq!(set.images, vec![dos]);
                assert_eq!(rules.policy, MediaPolicy::WorkingCopy);
                assert!(rules.media_direct.iter().any(|e| e == "zip"));
            }
            other => panic!("{other:?}"),
        }
        // A bare floppy keeps the 1.0 path.
        let dsk = dir.path().join("Sorcery.dsk");
        assert_eq!(
            content_spec("cap32", &GameContent::Files(vec![dsk.clone()]), &prefs),
            ContentSpec::File(dsk)
        );
    }

    #[test]
    fn game_key_is_the_save_name() {
        let id = GameIdentity::legacy("Jeu", Path::new("/s/hatari"));
        assert_eq!(game_key(&id), "Jeu");
    }

    /// Design v5.0 §2.1-§2.2: `m3u_launch` and `save_scope` from `cores.toml`; the launch text turns a single CPC
    /// file into a set and is lower-cased for VICE.
    #[test]
    fn eight_bit_rules_and_launch_text() {
        let prefs = CorePreferences::builtin();
        assert_eq!(save_scope(&prefs, "cap32"), SaveScope::Game);
        assert_eq!(save_scope(&prefs, "vice_x64"), SaveScope::Core);
        assert_eq!(save_scope(&prefs, "nope"), SaveScope::Core);
        let cpc = content_spec("cap32", &files(&["/g/Sorcery.dsk"]), &prefs);
        assert_eq!(cpc, ContentSpec::File(PathBuf::from("/g/Sorcery.dsk")));
        let with = with_launch(
            cpc.clone(),
            Some(" RUN\"SORCERY "),
            M3uLaunch::Command,
            || direct_rules(&prefs, "cap32"),
        );
        match with {
            ContentSpec::Media { set, rules } => {
                assert_eq!(set.launch.as_deref(), Some("RUN\"SORCERY"));
                assert_eq!(set.images, vec![PathBuf::from("/g/Sorcery.dsk")]);
                assert_eq!(set.name, "Sorcery");
                assert_eq!(rules.policy, MediaPolicy::Direct);
                assert_eq!(rules.m3u_launch, M3uLaunch::Command);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            with_launch(
                cpc.clone(),
                Some("  "),
                M3uLaunch::Command,
                || unreachable!()
            ),
            cpc
        );
        assert_eq!(
            with_launch(
                ContentSpec::NoGame,
                Some("RUN"),
                M3uLaunch::Command,
                || unreachable!()
            ),
            ContentSpec::NoGame
        );
        let c64 = content_spec("vice_x64", &files(&["/g/Game.d64"]), &prefs);
        match with_launch(c64, Some("INTRO"), M3uLaunch::Program, || unreachable!()) {
            ContentSpec::Media { set, rules } => {
                assert_eq!(set.launch.as_deref(), Some("intro"));
                assert_eq!(rules.policy, MediaPolicy::WorkingCopy);
                assert_eq!(rules.m3u_launch, M3uLaunch::Program);
            }
            other => panic!("{other:?}"),
        }
        match content_spec("hatari", &files(&["/g/Nova.st"]), &prefs) {
            ContentSpec::Media { rules, .. } => assert_eq!(rules.m3u_launch, M3uLaunch::None),
            other => panic!("{other:?}"),
        }
    }

    fn disc_game(path: &str, media: &[&str], entry: Option<&str>) -> emu_library::Game {
        emu_library::Game {
            id: emu_library::GameId(1),
            system: "megacd".into(),
            path: PathBuf::from(path),
            entry: entry.map(str::to_owned),
            title: "Dune".into(),
            identification: emu_library::Identification::Unknown,
            size: 0,
            crc32: None,
            sha1: None,
            favorite: false,
            last_played_unix: None,
            play_count: 0,
            media: media.iter().map(PathBuf::from).collect(),
            is_dir: false,
            region: None,
            needs_32x: false,
        }
    }

    /// Order of design v8.4 section 6: `cores.toml`, a playlist, the disk control of the `.info`, then the question.
    #[test]
    fn how_a_core_changes_discs() {
        let prefs = CorePreferences::builtin();
        let change = |core: &str, info: Option<&str>| {
            let id = CoreId::new(core).unwrap();
            let info = info.map(|text| {
                let text = format!("display_name = \"X\"\n{text}\n");
                emu_assets::cores::parse_info(id.clone(), &text).unwrap()
            });
            disc_change(&prefs, &id, info.as_ref())
        };
        let m3u = "supported_extensions = \"cue|m3u\"";
        let control = "supported_extensions = \"cue\"\ndisk_control = \"true\"";
        let both = "supported_extensions = \"cue|m3u\"\ndisk_control = \"true\"";
        let none = "supported_extensions = \"cue\"\ndisk_control = \"false\"";
        assert_eq!(
            change("genesis_plus_gx", Some(m3u)),
            DiscChange::DiskControl
        );
        assert_eq!(change("genesis_plus_gx", None), DiscChange::DiskControl);
        assert_eq!(change("acme", Some(both)), DiscChange::Playlist);
        assert_eq!(change("acme", Some(m3u)), DiscChange::Playlist);
        assert_eq!(change("acme", Some(control)), DiscChange::DiskControl);
        assert_eq!(change("acme", Some(none)), DiscChange::AskAtLaunch);
        assert_eq!(change("acme", None), DiscChange::AskAtLaunch);
    }

    #[test]
    fn a_core_that_says_it_cannot_change_discs_gets_one_unless_cores_toml_knows_better() {
        let prefs = CorePreferences::builtin();
        let text =
            "display_name = \"X\"\nsupported_extensions = \"cue|m3u\"\ndisk_control = \"false\"\n";
        for (core, expected) in [
            ("yabause", DiscChange::AskAtLaunch),
            ("genesis_plus_gx", DiscChange::DiskControl),
        ] {
            let id = CoreId::new(core).unwrap();
            let info = emu_assets::cores::parse_info(id.clone(), text).unwrap();
            assert_eq!(disc_change(&prefs, &id, Some(&info)), expected, "{core}");
        }
    }

    /// The scan puts such a playlist in the machine as soon as it lists one CD. Its discs are given in place: the archive
    /// would reach the core as it is.
    #[test]
    fn a_playlist_with_an_archive_is_refused_whatever_the_core() {
        let prefs = CorePreferences::builtin();
        let core = CoreId::new("acme").unwrap();
        let game = disc_game("/g/Dune.m3u", &["/g/a.zip", "/g/b.cue"], None);
        assert_eq!(
            plan_added_disc_launch(&game, None, &core, &prefs, None),
            Err(LaunchRefusal::ArchivedDisc)
        );
        let text = "display_name = \"X\"\nsupported_extensions = \"cue|m3u\"\n";
        let info = emu_assets::cores::parse_info(core.clone(), text).unwrap();
        for media in [["/g/a.zip", "/g/b.cue"], ["/g/a.cue", "/g/b.7z"]] {
            let game = disc_game("/g/Dune.m3u", &media, None);
            assert_eq!(
                plan_added_disc_launch(&game, None, &core, &prefs, Some(&info)),
                Err(LaunchRefusal::ArchivedDisc)
            );
        }
    }

    #[test]
    fn plan_disc_launch_cases() {
        let prefs = CorePreferences::builtin();
        let core = CoreId::new("genesis_plus_gx").unwrap();
        let plan = |g| plan_disc_launch(&g, None, &core, &prefs);
        assert_eq!(
            plan(disc_game("/g/Dune.cue", &[], None)),
            Ok(ContentSpec::File(PathBuf::from("/g/Dune.cue")))
        );
        assert_eq!(
            plan(disc_game("/g/Dune.m3u", &["/g/a.cue", "/g/b.cue"], None)),
            Ok(ContentSpec::File(PathBuf::from("/g/Dune.m3u")))
        );
        assert_eq!(
            plan(disc_game("/g/Dune.zip", &[], Some("Dune.cue"))),
            Err(LaunchRefusal::ArchivedDisc)
        );
        assert_eq!(
            plan(disc_game("/g/Dune.ZIP", &[], None)),
            Err(LaunchRefusal::ArchivedDisc)
        );
        assert_eq!(
            plan(disc_game("/g/Dune.7Z", &[], None)),
            Err(LaunchRefusal::ArchivedDisc)
        );
        match plan(disc_game(
            "/g/Lunar (Disc 1).cue",
            &["/g/Lunar (Disc 1).cue", "/g/Lunar (Disc 2).cue"],
            None,
        )) {
            Ok(ContentSpec::Media { set, rules }) => {
                assert_eq!(rules.policy, MediaPolicy::Direct);
                assert_eq!(rules.media_direct, ["cue", "chd", "iso"]);
                assert_eq!(set.images.len(), 2);
                assert_eq!(set.playlist, None);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn plan_disc_launch_multi_disc_by_core() {
        let prefs = CorePreferences::builtin();
        let game = disc_game(
            "/g/A (Disc 1).chd",
            &["/g/A (Disc 1).chd", "/g/A (Disc 2).chd"],
            None,
        );
        let md = |core: &str| {
            let id = CoreId::new(core).unwrap();
            match plan_disc_launch(&game, None, &id, &prefs).unwrap() {
                ContentSpec::Media { rules, .. } => rules.multi_disc,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(md("genesis_plus_gx"), MultiDisc::DiskControl);
        assert_eq!(md("picodrive"), MultiDisc::DiskControl);
        assert_eq!(md("pcsx_rearmed"), MultiDisc::Playlist);
        let id = CoreId::new("picodrive").unwrap();
        let one = disc_game("/g/A.chd", &["/g/A.chd"], None);
        assert_eq!(
            plan_disc_launch(&one, None, &id, &prefs),
            Ok(ContentSpec::File(PathBuf::from("/g/A.chd")))
        );
    }

    /// 7.0: a disc whose header names another system than the game's is refused (a Sega CD disc filed under
    /// `psx`); the right system, an unreadable header and a `.chd` never refuse.
    #[test]
    fn foreign_disc_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let mut sector = b"SEGADISCSYSTEM  ".to_vec();
        sector.resize(0x220, 0);
        let iso = tmp.path().join("Disc.iso");
        std::fs::write(&iso, &sector).unwrap();
        let prefs = CorePreferences::builtin();
        let core = CoreId::new("pcsx_rearmed").unwrap();
        let path = iso.to_str().unwrap();
        let mut game = disc_game(path, &[], None);
        game.system = "psx".into();
        assert_eq!(
            plan_disc_launch(&game, None, &core, &prefs),
            Err(LaunchRefusal::ForeignDisc)
        );
        game.system = "megacd".into();
        assert!(plan_disc_launch(&game, None, &core, &prefs).is_ok());
        // A playlist is judged by its first disc.
        let m3u = tmp.path().join("g.m3u");
        std::fs::write(&m3u, "Disc.iso\n").unwrap();
        let mut game = disc_game(m3u.to_str().unwrap(), &[path, path], None);
        game.system = "psx".into();
        assert_eq!(
            plan_disc_launch(&game, None, &core, &prefs),
            Err(LaunchRefusal::ForeignDisc)
        );
        // No header to read: no refusal.
        let mut game = disc_game("/nowhere/Game.cue", &[], None);
        game.system = "psx".into();
        assert!(plan_disc_launch(&game, None, &core, &prefs).is_ok());
    }

    /// 7.0: the card of another PlayStation core is copied once; a core without `save_family` copies nothing.
    #[test]
    fn memory_card_is_adopted_from_the_family() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path();
        let prefs = CorePreferences::builtin();
        std::fs::create_dir_all(saves.join("pcsx_rearmed")).unwrap();
        std::fs::write(saves.join("pcsx_rearmed/GTA.srm"), [7u8; 128]).unwrap();
        let swan = CoreId::new("swanstation").unwrap();
        assert_eq!(
            adopt_memory_card(&prefs, &swan, saves, "GTA").as_deref(),
            Some("pcsx_rearmed")
        );
        assert_eq!(
            std::fs::read(saves.join("swanstation/GTA.srm")).unwrap(),
            [7u8; 128]
        );
        // Present now: nothing more.
        assert_eq!(adopt_memory_card(&prefs, &swan, saves, "GTA"), None);
        let opera = CoreId::new("opera").unwrap();
        assert_eq!(adopt_memory_card(&prefs, &opera, saves, "GTA"), None);
        // A reset leaves the marker: no adoption for this game and core, other games unaffected.
        std::fs::write(saves.join("pcsx_rearmed/Other.srm"), [1u8; 128]).unwrap();
        std::fs::write(saves.join("pcsx_rearmed/GTA2.srm"), [2u8; 128]).unwrap();
        let marker = no_adopt_marker(saves, &swan, "GTA2");
        std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
        std::fs::write(&marker, b"").unwrap();
        assert_eq!(adopt_memory_card(&prefs, &swan, saves, "GTA2"), None);
        assert!(!saves.join("swanstation/GTA2.srm").exists());
        assert!(adopt_memory_card(&prefs, &swan, saves, "Other").is_some());
        assert!(!saves.join("opera").exists());
    }

    /// 7.0: a `.pbp` (and every PlayStation image) is handed over in place, never copied: single file from the
    /// CLI, and several discs planned by the library go through `media_direct`.
    #[test]
    fn pbp_is_never_copied() {
        let prefs = CorePreferences::builtin();
        for core in ["pcsx_rearmed", "swanstation", "mednafen_psx"] {
            let id = CoreId::new(core).unwrap();
            let files = GameContent::Files(vec![PathBuf::from("/jeux/FF7 (Disc 1).pbp")]);
            assert_eq!(
                content_spec(core, &files, &prefs),
                ContentSpec::File(PathBuf::from("/jeux/FF7 (Disc 1).pbp")),
                "{core}"
            );
            assert!(prefs.media_direct(&id).iter().any(|e| e == "pbp"), "{core}");
            let mut game = disc_game(
                "/jeux/FF7 (Disc 1).pbp",
                &["/jeux/FF7 (Disc 1).pbp", "/jeux/FF7 (Disc 2).pbp"],
                None,
            );
            game.system = "psx".into();
            match plan_disc_launch(&game, None, &id, &prefs).unwrap() {
                ContentSpec::Media { rules, .. } => {
                    assert_eq!(rules.policy, MediaPolicy::Direct, "{core}");
                    assert!(rules.media_direct.iter().any(|e| e == "pbp"), "{core}");
                }
                other => panic!("{other:?}"),
            }
        }
    }
}
