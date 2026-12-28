//! Custom system definitions (design 8.0 §2.1, ADR 0025): `<data>/systems/<id>.toml`, validation, retirement.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

use crate::arcade::{ARCADE_SOURCES, arcade_source};
use crate::catalog::Catalog;
use crate::error::LibraryError;
use crate::systems::{DatSource, InputDefault, SystemInfo, SystemKind, SystemOrigin};

#[cfg(test)]
mod tests;

pub(crate) struct Machine {
    pub(crate) database: String,
    pub(crate) id: String,
    pub(crate) tier: MachineTier,
}

/// Folder names of `<data>` and Windows device names: never the id of a system (ADR 0025 §2).
const DATA_FOLDERS: &[&str] = &[
    "roms",
    "system",
    "saves",
    "states",
    "cores",
    "cache",
    "logs",
    "covers",
    "database",
    "rangement",
    "systems",
    "assets",
    "gameoptions",
];

/// Longest id, name, database, extension, core id, quoted text (error messages).
const MAX_ID: usize = 24;
const MAX_NAME: usize = 64;
const MAX_DATABASE: usize = 128;
const MAX_EXTENSION: usize = 8;
const MAX_EXTENSIONS: usize = 64;
const MAX_CORES: usize = 8;
const MAX_ARCADE_CORES: usize = 32;
const MAX_CORE_ID: usize = 64;
const MAX_INFO_NAME: usize = 128;
const MAX_CREATED_BY: usize = 32;
const MAX_IGNORED_FIRMWARE: usize = 64;
const MAX_QUOTED: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTable {
    machine: Vec<RawMachine>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMachine {
    database: String,
    id: String,
    tier: RawTier,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawTier {
    Cartridge,
    Disc,
    Computer,
    Arcade,
}

struct Table {
    machines: Vec<Machine>,
    by_database: HashMap<String, usize>,
    ids: HashSet<String>,
}

const TABLE: &str = include_str!("../data/libretro_ids.toml");

fn table() -> &'static Table {
    static TABLE_ONCE: OnceLock<Table> = OnceLock::new();
    TABLE_ONCE.get_or_init(|| {
        let raw: RawTable = toml::from_str(TABLE).unwrap_or_else(|e| {
            // Unreachable in a tested build; no table keeps every id free rather than aborting.
            tracing::error!("embedded libretro_ids.toml is invalid: {e}");
            RawTable {
                machine: Vec::new(),
            }
        });
        let machines: Vec<Machine> = raw
            .machine
            .into_iter()
            .map(|m| Machine {
                database: m.database,
                id: m.id,
                tier: match m.tier {
                    RawTier::Cartridge => MachineTier::Cartridge,
                    RawTier::Disc => MachineTier::Disc,
                    RawTier::Computer => MachineTier::Computer,
                    RawTier::Arcade => MachineTier::Arcade,
                },
            })
            .collect();
        Table {
            by_database: machines
                .iter()
                .enumerate()
                .map(|(i, m)| (m.database.clone(), i))
                .collect(),
            ids: machines.iter().map(|m| m.id.clone()).collect(),
            machines,
        }
    })
}

#[cfg(test)]
pub(crate) fn machines() -> &'static [Machine] {
    &table().machines
}

/// `len` bytes of lower-case ASCII letters and digits, plus `extra`.
fn is_lower_token(s: &str, len: std::ops::RangeInclusive<usize>, extra: &[u8]) -> bool {
    len.contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || extra.contains(&b))
}

/// `[a-z0-9]{1,24}`.
pub(crate) fn is_valid_id_syntax(id: &str) -> bool {
    is_lower_token(id, 1..=MAX_ID, b"")
}

fn is_windows_device_id(id: &str) -> bool {
    matches!(id, "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|prefix| {
            id.strip_prefix(prefix)
                .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
        })
}

/// Names a folder of `<data>` or a Windows device: never an id, whatever the database.
pub(crate) fn is_forbidden_id(id: &str) -> bool {
    is_windows_device_id(id) || DATA_FOLDERS.contains(&id)
}

fn is_label_char(c: char) -> bool {
    c.is_alphanumeric() || " -_+.,'&!()".contains(c)
}

/// White list of `name` and `database` (ADR 0025 §2): 1 to `max` characters, letters, digits, space and `-_+.,'&!()`
/// only, no `..`, no space or dot at either end.
pub(crate) fn is_valid_label(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.chars().count())
        && s.chars().all(is_label_char)
        && !s.contains("..")
        && !s.starts_with([' ', '.'])
        && !s.ends_with([' ', '.'])
}

/// At most [`MAX_QUOTED`] characters of untrusted text, for an error message.
fn clip(s: &str) -> String {
    safe_chars(s).take(MAX_QUOTED).collect()
}

pub(crate) fn is_unsafe_text_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00ad}'
                | '\u{061c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        )
}

/// Displayed text (`info_name`, `created_by`): control and bidirectional characters removed, nothing else changed.
fn clean_text(s: &str) -> String {
    safe_chars(s).collect()
}

fn safe_chars(s: &str) -> impl Iterator<Item = char> {
    s.chars().filter(|c| !is_unsafe_text_char(*c))
}

/// `[a-z0-9]{1,8}`.
fn is_valid_extension(ext: &str) -> bool {
    is_lower_token(ext, 1..=MAX_EXTENSION, b"")
}

/// `[a-z0-9_-]{1,64}`: the syntax of a core id (`emu_assets::CoreId`).
pub(crate) fn is_valid_core_id(id: &str) -> bool {
    is_lower_token(id, 1..=MAX_CORE_ID, b"_-")
}

/// `CON`, `PRN`, `AUX`, `NUL`, `COM0-9`, `LPT0-9` (also with `¹²³`), `CONIN$`, `CONOUT$`, in any case, alone or
/// followed by an extension (Windows ignores everything from the first `.` and trailing spaces before it).
fn is_windows_device_name(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    ["COM", "LPT"].iter().any(|prefix| {
        upper.strip_prefix(prefix).is_some_and(|n| {
            let mut chars = n.chars();
            matches!(
                (chars.next(), chars.next()),
                (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None)
            )
        })
    })
}

/// Lower-case ASCII letters and digits, 24 at most: of the part after the manufacturer (`Acme - Foo` -> `foo`)
/// when `manufacturer` is set and the name has one.
fn reduce(name: &str, manufacturer: bool) -> String {
    let part = if manufacturer {
        name.split_once(" - ").map_or(name, |(_, rest)| rest)
    } else {
        name
    };
    let reduced = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .take(MAX_ID)
            .collect()
    };
    let r = reduced(part);
    if r.is_empty() && manufacturer {
        reduced(name)
    } else {
        r
    }
}

/// Files of a definition, as TOML (format 1 to 4, ADR 0025 §2). The writer and the reader share these shapes.
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct RawDefinition {
    format: u32,
    render: String,
    system: RawSystem,
    cores: RawCores,
    origin: RawOrigin,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct RawSystem {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    database: Option<String>,
    extensions: Vec<String>,
    #[serde(default)]
    dat: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    screenscraper: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    igdb: Option<u32>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct RawCores {
    list: Vec<String>,
    #[serde(default)]
    ignored_firmware: Vec<String>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct RawOrigin {
    core: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    info_name: Option<String>,
    created_by: String,
    created_unix: u64,
}

/// A parse message without the document: bounded, since a definition is a file the user may have edited by hand.
fn syntax(message: impl std::fmt::Display) -> DefinitionError {
    let message = message.to_string().replace('\n', " ");
    DefinitionError::Syntax(safe_chars(&message).take(200).collect())
}

/// Most parts of one key (`a.b.c`: 3) and most brackets open at once in [`parse_bounded_toml`]; a definition needs 2 of
/// each. `toml` recurses once per table or array, to convert as to free: at worst here 56 levels, where it takes 80.
const MAX_KEY_PARTS: usize = 8;
const MAX_OPEN_BRACKETS: usize = 4;

/// Parses untrusted TOML that cannot overflow the stack. `toml` limits the parts of a key and the open brackets, each
/// alone: thousands of levels fit in a few KiB when both are combined. The depth is checked before it is called.
pub fn parse_bounded_toml(text: &str) -> Result<toml::Table, DefinitionError> {
    check_depth(text).map_err(syntax)?;
    toml::from_str(text).map_err(|e| syntax(e.message()))
}

/// Cuts the text exactly like the lexer of `toml`: a string seen where it sees none would hide some depth.
fn check_depth(text: &str) -> Result<(), &'static str> {
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut closers = Vec::new();
    let mut parts = 1;
    while let Some(b) = rest.bytes().next() {
        let mut len = 1;
        match b {
            b' ' | b'\t' => {}
            b'.' => parts += 1,
            b'=' | b',' | b'\r' | b'\n' => parts = 1,
            b'[' | b'{' => {
                closers.push(if b == b'[' { b']' } else { b'}' });
                parts = 1;
            }
            b']' | b'}' => {
                // The parser skips a wrong one and goes on, deeper than it would seem here.
                if closers.pop() != Some(b) {
                    return Err("unbalanced brackets");
                }
                parts = 1;
            }
            b'#' => len = rest.find(['\r', '\n']).unwrap_or(rest.len()),
            b'"' | b'\'' => len = string_len(rest.as_bytes()).ok_or("unterminated string")?,
            _ => {
                len = rest.find(BARE_WORD_ENDS).unwrap_or(rest.len());
                if rest[..len].contains(['"', '\'']) {
                    return Err("quote inside a word");
                }
            }
        }
        if parts > MAX_KEY_PARTS || closers.len() > MAX_OPEN_BRACKETS {
            return Err("nested too deeply");
        }
        rest = &rest[len..];
    }
    Ok(())
}

const BARE_WORD_ENDS: &[char] = &[
    '.', '=', ',', '[', ']', '{', '}', ' ', '\t', '#', '\r', '\n',
];

/// Length of the string `s` starts with, its quotes included; `None`: not closed.
fn string_len(s: &[u8]) -> Option<usize> {
    let quote = s[0];
    let triple = [quote; 3];
    let multiline = s.starts_with(&triple);
    let mut i = if multiline { 3 } else { 1 };
    loop {
        match *s.get(i)? {
            // Only these two escapes matter here.
            b'\\' if quote == b'"' => {
                i += 1 + usize::from(matches!(s.get(i + 1), Some(b'"' | b'\\')));
            }
            b'\n' if !multiline => return None,
            b if b == quote && !multiline => return Some(i + 1),
            b if b == quote && s[i..].starts_with(&triple) => {
                // One or two more quotes belong to the string.
                let more = s[i + 3..].iter().take(2).take_while(|b| **b == quote);
                return Some(i + 3 + more.count());
            }
            _ => i += 1,
        }
    }
}

/// Text of a definition to a draft (no validation but the format, with the kind of extensions it goes with, the render
/// and the DAT names).
fn parse_definition(bytes: &[u8]) -> Result<CustomSystemDraft, DefinitionError> {
    let text = std::str::from_utf8(bytes).map_err(|_| syntax("text is not UTF-8"))?;
    let table = parse_bounded_toml(text)?;
    let format = match table.get("format").and_then(toml::Value::as_integer) {
        Some(n) if n > i64::from(CUSTOM_COMPUTER_FORMAT) => {
            return Err(DefinitionError::NewerFormat(
                u32::try_from(n).unwrap_or(u32::MAX),
            ));
        }
        Some(n) => u32::try_from(n).unwrap_or(0),
        None => 0,
    };
    if !matches!(
        format,
        CUSTOM_FORMAT | CUSTOM_DISC_FORMAT | CUSTOM_ARCADE_FORMAT | CUSTOM_COMPUTER_FORMAT
    ) {
        return Err(syntax("format missing or invalid"));
    }
    if let Some(render) = table.get("render").and_then(toml::Value::as_str)
        && render != "software"
    {
        return Err(DefinitionError::UnsupportedRender(clip(render)));
    }
    let raw: RawDefinition = table.try_into().map_err(|e| syntax(e.message()))?;
    // The draft keeps no format, its extensions tell it (but for a computer, which `validate_fields` checks): a file
    // where the two disagree is refused here.
    let extensions = &raw.system.extensions;
    let foreign = match format {
        CUSTOM_ARCADE_FORMAT => extensions
            .iter()
            .find(|e| !ARCHIVE_EXTENSIONS.contains(&e.as_str())),
        CUSTOM_DISC_FORMAT => extensions.iter().find(|e| !is_custom_disc_extension(e)),
        CUSTOM_COMPUTER_FORMAT => None,
        _ => extensions
            .first()
            .filter(|_| all_disc(extensions) || all_archives(extensions)),
    };
    if let Some(ext) = foreign {
        return Err(DefinitionError::ForbiddenExtension(clip(ext)));
    }
    if format == CUSTOM_ARCADE_FORMAT && !all_archives(extensions) {
        return Err(DefinitionError::InvalidExtension(
            "zip and 7z expected".to_owned(),
        ));
    }
    let mut dats = Vec::with_capacity(raw.system.dat.len());
    for name in &raw.system.dat {
        dats.push(
            DatSource::from_id(name).ok_or_else(|| DefinitionError::UnsupportedDat(clip(name)))?,
        );
    }
    Ok(CustomSystemDraft {
        id: raw.system.id,
        name: raw.system.name,
        database: raw.system.database,
        extensions: raw.system.extensions,
        dats,
        screenscraper: raw.system.screenscraper,
        igdb: raw.system.igdb,
        cores: raw.cores.list,
        ignored_firmware: raw.cores.ignored_firmware,
        computer: format == CUSTOM_COMPUTER_FORMAT,
        origin: DefinitionOrigin {
            core: raw.origin.core,
            info_name: raw.origin.info_name.map(|n| clean_text(&n)),
            created_by: clean_text(&raw.origin.created_by),
            created_unix: raw.origin.created_unix,
        },
    })
}

/// Opens a regular file without ever blocking (a FIFO swapped in after the check must not hang the start).
fn open_regular(path: &Path) -> Result<fs::File, DefinitionError> {
    let meta = fs::symlink_metadata(path).map_err(syntax)?;
    if !meta.file_type().is_file() {
        return Err(DefinitionError::NotRegularFile);
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(syntax)?;
    if !file.metadata().map_err(syntax)?.is_file() {
        return Err(DefinitionError::NotRegularFile);
    }
    Ok(file)
}

/// Reads one definition file: regular, at most [`MAX_DEFINITION_SIZE`] bytes.
pub(crate) fn read_definition(path: &Path) -> Result<CustomSystemDraft, DefinitionError> {
    let file = open_regular(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_DEFINITION_SIZE + 1)
        .read_to_end(&mut bytes)
        .map_err(syntax)?;
    if bytes.len() as u64 > MAX_DEFINITION_SIZE {
        return Err(DefinitionError::TooLarge);
    }
    parse_definition(&bytes)
}

/// A definition file of the folder `stem.toml`, read and validated against the systems already loaded.
pub(crate) fn load_definition(
    path: &Path,
    stem: &str,
    ctx: &Context,
) -> Result<CustomSystemDraft, DefinitionError> {
    let draft = read_definition(path)?;
    validate_id(&draft, ctx, false)?;
    if draft.id != stem {
        return Err(DefinitionError::IdNotFileName);
    }
    validate_fields(&draft, ctx)?;
    Ok(draft)
}

/// The system of the catalog: every extension is valid under `roms/<id>/` only (ADR 0025 §12).
pub(crate) fn build_system(draft: &CustomSystemDraft) -> SystemInfo {
    let mut extensions: Vec<String> = Vec::new();
    for ext in &draft.extensions {
        if !extensions.contains(ext) {
            extensions.push(ext.clone());
        }
    }
    // Its playlists, in its folder only: never written in the definition.
    if draft.computer {
        extensions.push(COMPUTER_PLAYLIST.to_owned());
    }
    let mut dats: Vec<DatSource> = Vec::new();
    for dat in &draft.dats {
        if !dats.contains(dat) {
            dats.push(*dat);
        }
    }
    SystemInfo {
        id: draft.id.clone(),
        name: draft.name.clone(),
        folder_extensions: extensions.clone(),
        extensions,
        header: None,
        database: draft.database.clone(),
        screenscraper: draft.screenscraper,
        igdb: draft.igdb,
        kind: if draft.computer {
            SystemKind::Computer
        } else {
            SystemKind::Console
        },
        dats,
        folder_games: false,
        default_input: InputDefault::Keyboard,
        disc: draft.is_disc(),
        group_discs: true,
        origin: SystemOrigin::Custom,
    }
}

pub(crate) fn build_custom(draft: &CustomSystemDraft, file: &Path) -> CustomSystem {
    CustomSystem {
        id: draft.id.clone(),
        cores: draft.cores.clone(),
        ignored_firmware: draft.ignored_firmware.clone(),
        origin: draft.origin.clone(),
        file: file.to_path_buf(),
    }
}

fn io_error(path: &Path, source: std::io::Error) -> LibraryError {
    LibraryError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn invalid(path: &Path, message: &str) -> LibraryError {
    io_error(
        path,
        std::io::Error::new(std::io::ErrorKind::InvalidInput, message.to_owned()),
    )
}

/// Moves `from` to `to` without ever overwriting, and finishes an interrupted move (ADR 0023, amendment of
/// 2026-11-27, step (2)). Names are compared exactly, byte for byte (`Path::exists` also answers for another case
/// on Windows and macOS). Only `to` present: already done. Both present and identical (one file, or the same
/// content, a definition being at most 64 Kio): the source is removed. Both present and different, or a name of
/// another case in the way: error (« place prise »), nothing changes. Only `from` present: a hard link then the
/// removal of the first name; where the file system has no links, a copy to a temporary name of the destination
/// folder, synced, then placed. Never deletes data: the source goes away only once the target holds it.
pub(crate) fn move_no_overwrite(from: &Path, to: &Path) -> Result<(), LibraryError> {
    move_no_overwrite_with(from, to, &|a, b| fs::hard_link(a, b), &|p| {
        fs::remove_file(p)
    })
}

/// [`move_no_overwrite`] through `link` and `remove` (fault injection of the switch end, no-link file systems).
pub(crate) fn move_no_overwrite_with(
    from: &Path,
    to: &Path,
    link: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
    remove: &dyn Fn(&Path) -> std::io::Result<()>,
) -> Result<(), LibraryError> {
    let taken = |at: &Path| {
        io_error(
            at,
            std::io::Error::new(std::io::ErrorKind::AlreadyExists, "place already taken"),
        )
    };
    match (
        exact_entry(from).map_err(|e| io_error(from, e))?,
        exact_entry(to).map_err(|e| io_error(to, e))?,
    ) {
        (false, true) => return Ok(()),
        (false, false) => {
            return Err(io_error(
                from,
                std::io::Error::from(std::io::ErrorKind::NotFound),
            ));
        }
        (true, true) => {
            return if same_definition(from, to) {
                remove(from).map_err(|e| io_error(from, e))
            } else {
                Err(taken(to))
            };
        }
        (true, false) => {}
    }
    if folded_entry_exists(to).map_err(|e| io_error(to, e))? {
        return Err(taken(to));
    }
    match link(from, to) {
        Ok(()) => return remove(from).map_err(|e| io_error(from, e)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(io_error(to, e)),
        Err(_) => {}
    }
    // No hard links here: copy next to the destination under a name the catalog ignores, then place it.
    let temporary = to.with_file_name(format!(".{}.emu-rust-tmp", id_of_name(to)));
    let _ = remove(&temporary);
    let copied = (|| {
        let mut source = fs::File::open(from)?;
        let mut target = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        std::io::copy(&mut source, &mut target)?;
        target.sync_all()
    })();
    let placed = copied.and_then(|()| match link(&temporary, to) {
        Ok(()) => remove(&temporary),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
        // No atomic « rename without overwriting » in std: the name was checked free just above, and the tidy
        // lock keeps emu-rust itself out of the window.
        Err(_) if folded_entry_exists(to)? => {
            Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
        }
        Err(_) => fs::rename(&temporary, to),
    });
    if let Err(e) = placed {
        // Our own temporary: the source is untouched.
        let _ = remove(&temporary);
        return Err(io_error(to, e));
    }
    remove(from).map_err(|e| io_error(from, e))
}

/// The id a definition file name stands for (`zzdemo-5.replaced.toml`, `zzdemo.toml`): names the temporary copy.
fn id_of_name(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("definition");
    match parse_retired_name(name) {
        Some((id, _, _)) => id,
        None => name.strip_suffix(".toml").unwrap_or(name).to_owned(),
    }
}

/// A directory entry of that exact name (never a different case), `false` for a missing folder.
pub(crate) fn exact_entry(path: &Path) -> std::io::Result<bool> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(false);
    };
    entries_named(dir, |found| found == name)
}

/// An entry that is not `path` but whose name differs from it only by the case of ASCII letters.
fn folded_entry_exists(path: &Path) -> std::io::Result<bool> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(false);
    };
    let wanted = name.to_string_lossy().to_ascii_lowercase();
    entries_named(dir, |found| {
        found != name && found.to_string_lossy().to_ascii_lowercase() == wanted
    })
}

fn entries_named(dir: &Path, matches: impl Fn(&std::ffi::OsStr) -> bool) -> std::io::Result<bool> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    for entry in entries {
        if matches(&entry?.file_name()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The two files are one file, or two regular files of at most 64 Kio with the same bytes.
fn same_definition(a: &Path, b: &Path) -> bool {
    if !is_regular_file(a) || !is_regular_file(b) {
        return false;
    }
    if same_file::is_same_file(a, b).unwrap_or(false) {
        return true;
    }
    let small = |p: &Path| fs::metadata(p).is_ok_and(|m| m.len() <= MAX_DEFINITION_SIZE);
    small(a) && small(b) && matches!((fs::read(a), fs::read(b)), (Ok(x), Ok(y)) if x == y)
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

/// `.retired/` of a definitions folder.
pub(crate) fn retired_dir(dir: &Path) -> PathBuf {
    dir.join(".retired")
}

/// `<id>-<unix>.toml` or `<id>-<unix>.replaced.toml`, id `[a-z0-9]{1,24}`, `unix` in canonical decimal: the only
/// names `.retired/` accepts.
pub(crate) fn parse_retired_name(name: &str) -> Option<(String, Retirement, u64)> {
    let (stem, why) = if let Some(stem) = name.strip_suffix(".replaced.toml") {
        (stem, Retirement::Replaced)
    } else {
        (name.strip_suffix(".toml")?, Retirement::Removed)
    };
    let (id, unix) = stem.rsplit_once('-')?;
    let number: u64 = unix.parse().ok()?;
    (is_valid_id_syntax(id) && number.to_string() == unix).then(|| (id.to_owned(), why, number))
}

/// Names read at most from `.retired/` (a folder the user may fill).
pub(crate) const MAX_RETIRED_READ: usize = 1024;

/// Machine with cartridges: the only format before 8.4, still written byte for byte.
pub const CUSTOM_FORMAT: u32 = 1;
/// Machine with CDs (8.4): an older version refuses it as a newer format.
pub const CUSTOM_DISC_FORMAT: u32 = 2;
/// The arcade machine (8.5): an older version refuses it as a newer format.
pub const CUSTOM_ARCADE_FORMAT: u32 = 3;
/// A computer (8.6): an older version refuses it as a newer format.
pub const CUSTOM_COMPUTER_FORMAT: u32 = 4;
/// The only id of the arcade machine, refused to a new machine of another kind.
pub const ARCADE_ID: &str = "arcade";
pub const MAX_DEFINITION_SIZE: u64 = 64 * 1024;
pub const MAX_DEFINITION_FILES: usize = 256;

/// 8.0 lists (ADR 0025 §9): never in a custom definition. `bin` handled by [`cartridge_extensions`].
pub const DISC_EXTENSIONS_8_0: &[&str] = &[
    "cue", "chd", "iso", "ccd", "toc", "gdi", "cdi", "mds", "mdf", "nrg", "pbp", "cso", "img",
    "bin",
];
/// The only extensions of a machine with CDs; never beside those of cartridges.
pub const CUSTOM_DISC_EXTENSIONS: &[&str] = &["cue", "chd", "iso"];
pub const ARCHIVE_EXTENSIONS: &[&str] = &["zip", "7z"];
pub const PLAYLIST_EXTENSIONS: &[&str] = &["m3u", "m3u8"];
/// Images of floppies and hard disks (not tapes, snapshots nor programs): the one list for added computers
/// (design v8.6 §5.3). The official ones keep the shorter list of the scan.
pub const DISK_IMAGE_EXTENSIONS: &[&str] = &[
    "dsk", "d64", "d71", "d81", "g64", "nib", "adf", "adz", "dms", "fdi", "ipf", "st", "msa",
    "dim", "stx", "atr", "xfd", "d88", "xdf", "hdm", "fd", "do", "po", "woz", "trd", "img", "hdf",
    "88d", "2hd", "dup", "2mg", "2img", "hdv", "dcm", "atx", "sap", "scl",
];

/// Text files that name disks by their paths (`cmd`: VICE, px68k, np2kai; `vfl`: VICE; `yaml`: AppleWin; `rvvm`: RVVM).
/// The core opens these where they are, so it could write to the originals instead of the working copies: never an
/// extension of an added computer.
const PATH_LIST_EXTENSIONS: &[&str] = &["cmd", "vfl", "yaml", "rvvm"];

/// An active custom definition as the catalog holds it (the system itself is a `SystemInfo` of the catalog).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomSystem {
    pub id: String,
    pub cores: Vec<String>,
    pub ignored_firmware: Vec<String>,
    pub origin: DefinitionOrigin,
    pub file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionOrigin {
    pub core: String,
    pub info_name: Option<String>,
    pub created_by: String,
    pub created_unix: u64,
}

/// What the settings and the « add » view edit; written by [`write_custom`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomSystemDraft {
    pub id: String,
    pub name: String,
    pub database: Option<String>,
    pub extensions: Vec<String>,
    pub dats: Vec<DatSource>,
    pub screenscraper: Option<u32>,
    pub igdb: Option<u32>,
    pub cores: Vec<String>,
    pub ignored_firmware: Vec<String>,
    /// A computer, to be written as [`CUSTOM_COMPUTER_FORMAT`]. Never with CD extensions nor for the arcade machine.
    pub computer: bool,
    pub origin: DefinitionOrigin,
}

/// Added to the extensions of a computer in memory ([`build_system`]).
const COMPUTER_PLAYLIST: &str = "m3u";

fn is_custom_disc_extension(ext: &str) -> bool {
    CUSTOM_DISC_EXTENSIONS.contains(&ext)
}

fn all_disc(extensions: &[String]) -> bool {
    !extensions.is_empty() && extensions.iter().all(|e| is_custom_disc_extension(e))
}

/// Exactly the extensions of the archives, in any order.
pub(crate) fn all_archives(extensions: &[String]) -> bool {
    extensions.len() == ARCHIVE_EXTENSIONS.len()
        && ARCHIVE_EXTENSIONS
            .iter()
            .all(|a| extensions.iter().any(|e| e == a))
}

/// Cores of the arcade machine after adding `core`: those with a list first ([`ARCADE_SOURCES`]), then the order of
/// addition. No duplicate.
pub fn arcade_cores(current: &[String], core: &str) -> Vec<String> {
    let mut added: Vec<&str> = Vec::new();
    for id in current.iter().map(String::as_str).chain([core]) {
        if !added.contains(&id) {
            added.push(id);
        }
    }
    let listed = ARCADE_SOURCES
        .iter()
        .map(|s| s.core)
        .filter(|id| added.contains(id));
    let others = added
        .iter()
        .copied()
        .filter(|id| arcade_source(id).is_none());
    listed.chain(others).map(str::to_owned).collect()
}

impl CustomSystemDraft {
    /// The arcade machine, written as [`CUSTOM_ARCADE_FORMAT`]: its extensions are exactly [`ARCHIVE_EXTENSIONS`].
    pub fn is_arcade(&self) -> bool {
        !self.computer && all_archives(&self.extensions)
    }

    /// A machine with CDs, written as [`CUSTOM_DISC_FORMAT`]: every extension is one of [`CUSTOM_DISC_EXTENSIONS`].
    pub fn is_disc(&self) -> bool {
        !self.computer && all_disc(&self.extensions)
    }

    pub fn from_custom(catalog: &Catalog, id: &str) -> Option<Self> {
        let custom = catalog.custom(id)?;
        let system = catalog.system(id).filter(|s| s.is_custom())?;
        let computer = system.kind == SystemKind::Computer;
        let mut extensions = system.extensions.clone();
        extensions.retain(|e| !(computer && e == COMPUTER_PLAYLIST));
        Some(CustomSystemDraft {
            id: system.id.clone(),
            name: system.name.clone(),
            database: system.libretro_name().map(str::to_owned),
            extensions,
            dats: system.dats.clone(),
            screenscraper: system.screenscraper,
            igdb: system.igdb,
            cores: custom.cores.clone(),
            ignored_firmware: custom.ignored_firmware.clone(),
            computer,
            origin: custom.origin.clone(),
        })
    }
}

/// What the validation needs to know of the other systems of a catalog (built once per load, or per call).
pub(crate) struct Context {
    /// Ids of the official systems, active or masked.
    officials: HashSet<String>,
    /// Every active id.
    active: HashSet<String>,
    /// `database` -> id of the custom system that owns it.
    database_owner: HashMap<String, String>,
    /// The machine that has [`ARCADE_ID`].
    arcade: Option<ArcadeOwner>,
}

enum ArcadeOwner {
    Arcade,
    /// Another kind of machine, added before 8.5: its name.
    Other(String),
}

impl Context {
    pub(crate) fn of(catalog: &Catalog) -> Self {
        let mut ctx = Context::officials(catalog.systems().iter().filter(|s| !s.is_custom()));
        ctx.officials
            .extend(catalog.masked_official().iter().map(|s| s.id.clone()));
        for s in catalog.systems().iter().filter(|s| s.is_custom()) {
            ctx.add_custom(s);
        }
        ctx
    }

    /// The official systems only.
    pub(crate) fn officials<'a>(officials: impl Iterator<Item = &'a SystemInfo>) -> Self {
        let ids: HashSet<String> = officials.map(|s| s.id.clone()).collect();
        Context {
            active: ids.clone(),
            officials: ids,
            database_owner: HashMap::new(),
            arcade: None,
        }
    }

    pub(crate) fn add_custom(&mut self, system: &SystemInfo) {
        self.active.insert(system.id.clone());
        if system.id == ARCADE_ID {
            self.arcade = Some(if system.is_arcade() {
                ArcadeOwner::Arcade
            } else {
                ArcadeOwner::Other(system.name.clone())
            });
        }
        if let Some(database) = system.libretro_name() {
            self.database_owner
                .entry(database.to_owned())
                .or_insert_with(|| system.id.clone());
        }
    }
}

/// Validation of the id, in the order of the errors (ADR 0025 §2, §3). `creating`: a new definition; otherwise the id
/// of a system that already exists (a file being read, an edit), where an id of the table taken by an official
/// system is a conflict of the catalog, not an error (§10).
pub(crate) fn validate_id(
    draft: &CustomSystemDraft,
    ctx: &Context,
    creating: bool,
) -> Result<(), DefinitionError> {
    if !is_valid_id_syntax(&draft.id) {
        return Err(DefinitionError::InvalidId);
    }
    if draft.is_arcade() {
        if draft.id != ARCADE_ID {
            return Err(DefinitionError::InvalidId);
        }
        // Even for an edit: it would replace the definition of the other machine.
        if let Some(ArcadeOwner::Other(name)) = &ctx.arcade {
            return Err(DefinitionError::ArcadeIdTaken(clip(name)));
        }
    } else if draft.id == ARCADE_ID && (creating || matches!(ctx.arcade, Some(ArcadeOwner::Arcade)))
    {
        return Err(DefinitionError::ReservedId);
    }
    if is_forbidden_id(&draft.id) {
        return Err(DefinitionError::ReservedId);
    }
    if is_reserved_id(&draft.id, draft.database.as_deref())
        && (creating || !ctx.officials.contains(&draft.id))
    {
        return Err(DefinitionError::ReservedId);
    }
    if creating && ctx.active.contains(&draft.id) {
        return Err(DefinitionError::DuplicateId);
    }
    Ok(())
}

/// Everything but the id.
pub(crate) fn validate_fields(
    draft: &CustomSystemDraft,
    ctx: &Context,
) -> Result<(), DefinitionError> {
    if !is_valid_label(&draft.name, MAX_NAME) {
        return Err(DefinitionError::InvalidName);
    }
    if let Some(database) = &draft.database {
        // A name of the table is a trusted value, accepted even outside the white list.
        if !is_valid_label(database, MAX_DATABASE) && known_id(database).is_none() {
            return Err(DefinitionError::InvalidDatabase);
        }
        if ctx
            .database_owner
            .get(database)
            .is_some_and(|owner| *owner != draft.id)
        {
            return Err(DefinitionError::DuplicateDatabase);
        }
    }
    if draft.extensions.is_empty() {
        return Err(DefinitionError::NoExtension);
    }
    let arcade = draft.is_arcade();
    if arcade {
        let unused = [
            ("database", draft.database.is_some()),
            ("dat", !draft.dats.is_empty()),
            ("screenscraper", draft.screenscraper.is_some()),
            ("igdb", draft.igdb.is_some()),
        ];
        if let Some((field, _)) = unused.into_iter().find(|(_, set)| *set) {
            return Err(DefinitionError::NotForArcade(field));
        }
    }
    let disc = draft.is_disc();
    let max_extensions = if disc {
        CUSTOM_DISC_EXTENSIONS.len()
    } else {
        MAX_EXTENSIONS
    };
    if draft.extensions.len() > max_extensions {
        return Err(DefinitionError::InvalidExtension(format!(
            "more than {max_extensions} extensions"
        )));
    }
    for ext in &draft.extensions {
        if !is_valid_extension(ext) {
            return Err(DefinitionError::InvalidExtension(clip(ext)));
        }
        let listed = ARCHIVE_EXTENSIONS.contains(&ext.as_str())
            || PLAYLIST_EXTENSIONS.contains(&ext.as_str())
            || (draft.computer && PATH_LIST_EXTENSIONS.contains(&ext.as_str()))
            // `bin` is the extension of cartridges too (Atari 2600): `cartridge_extensions` decides per core.
            // An `img` of a computer is a floppy or a hard disk.
            || (ext != "bin"
                && !(draft.computer && ext == "img")
                && DISC_EXTENSIONS_8_0.contains(&ext.as_str()));
        if listed && !disc && !arcade {
            return Err(DefinitionError::ForbiddenExtension(ext.clone()));
        }
    }
    // Redump for CDs, the other sources for cartridges.
    if let Some(dat) = draft
        .dats
        .iter()
        .find(|d| (**d == DatSource::Redump) != disc)
    {
        return Err(DefinitionError::UnsupportedDat(dat.id().to_owned()));
    }
    if draft.cores.is_empty() {
        return Err(DefinitionError::NoCore);
    }
    let max_cores = if arcade { MAX_ARCADE_CORES } else { MAX_CORES };
    if draft.cores.len() > max_cores {
        return Err(DefinitionError::TooManyCores);
    }
    if let Some(core) = draft.cores.iter().find(|c| !is_valid_core_id(c)) {
        return Err(DefinitionError::InvalidCore(clip(core)));
    }
    let origin = &draft.origin;
    let info_ok = origin
        .info_name
        .as_deref()
        .is_none_or(|n| clean_text(n).chars().count() <= MAX_INFO_NAME);
    if !is_valid_core_id(&origin.core)
        || !info_ok
        || clean_text(&origin.created_by).chars().count() > MAX_CREATED_BY
        // A TOML integer is signed: the file could not be read back.
        || i64::try_from(origin.created_unix).is_err()
    {
        return Err(DefinitionError::InvalidOrigin);
    }
    if draft.ignored_firmware.len() > MAX_IGNORED_FIRMWARE {
        return Err(DefinitionError::TooManyFirmware);
    }
    if let Some(path) = draft
        .ignored_firmware
        .iter()
        .find(|p| !is_safe_relative_path(p))
    {
        return Err(DefinitionError::UnsafeFirmwarePath(clip(path)));
    }
    Ok(())
}

pub fn validate_custom(
    draft: &CustomSystemDraft,
    catalog: &Catalog,
    creating: bool,
) -> Result<(), DefinitionError> {
    let ctx = Context::of(catalog);
    validate_id(draft, &ctx, creating)?;
    validate_fields(draft, &ctx)
}

/// The text of a definition (format 1 to 4) that is not a file of `systems/`, such as an import: bounded, read and
/// validated like one ([`Catalog::load`]), without the user's catalog. **Not checked**: that the identifier is free (an
/// official system or a machine already added may have it), that no other machine has the same `database`, that the
/// identifier is the name of a file, that the cores are installed. Before using the draft, the caller must go through
/// [`validate_custom`] or [`write_custom`] with the current catalog.
pub fn parse_custom(text: &str) -> Result<CustomSystemDraft, DefinitionError> {
    if text.len() as u64 > MAX_DEFINITION_SIZE {
        return Err(DefinitionError::TooLarge);
    }
    let draft = parse_definition(text.as_bytes())?;
    validate_alone(&draft)?;
    Ok(draft)
}

/// Exactly the text [`write_custom`] writes for this draft; refused when [`parse_custom`] would refuse it.
pub fn custom_text(draft: &CustomSystemDraft) -> Result<String, DefinitionError> {
    validate_alone(draft)?;
    definition_text(draft)
}

/// Validation of a definition that already exists, against the embedded official systems only.
fn validate_alone(draft: &CustomSystemDraft) -> Result<(), DefinitionError> {
    let ctx = Context::of(&Catalog::official());
    validate_id(draft, &ctx, false)?;
    validate_fields(draft, &ctx)
}

/// The file of a definition already validated: the only writer of the format. Refuses what no reader would take back.
fn definition_text(draft: &CustomSystemDraft) -> Result<String, DefinitionError> {
    let raw = RawDefinition {
        format: if draft.computer {
            CUSTOM_COMPUTER_FORMAT
        } else if draft.is_arcade() {
            CUSTOM_ARCADE_FORMAT
        } else if draft.is_disc() {
            CUSTOM_DISC_FORMAT
        } else {
            CUSTOM_FORMAT
        },
        render: "software".to_owned(),
        system: RawSystem {
            id: draft.id.clone(),
            name: draft.name.clone(),
            database: draft.database.clone(),
            extensions: draft.extensions.clone(),
            dat: draft.dats.iter().map(|d| d.id().to_owned()).collect(),
            screenscraper: draft.screenscraper,
            igdb: draft.igdb,
        },
        cores: RawCores {
            list: draft.cores.clone(),
            ignored_firmware: draft.ignored_firmware.clone(),
        },
        origin: RawOrigin {
            core: draft.origin.core.clone(),
            info_name: draft.origin.info_name.as_deref().map(clean_text),
            created_by: clean_text(&draft.origin.created_by),
            created_unix: draft.origin.created_unix,
        },
    };
    let text = toml::to_string(&raw).map_err(syntax)?;
    if text.len() as u64 > MAX_DEFINITION_SIZE {
        return Err(DefinitionError::TooLarge);
    }
    Ok(text)
}

/// Validates, then writes `<dir>/<id>.toml` atomically (a temporary file of the same folder, synced, renamed). A
/// definition the catalog already has is replaced (an edit); a new one never overwrites an existing file, even one
/// the catalog could not read. Text shown to the user (`info_name`, `created_by`) is cleaned of control and
/// bidirectional characters.
pub fn write_custom(
    dir: &Path,
    draft: &CustomSystemDraft,
    catalog: &Catalog,
) -> Result<PathBuf, LibraryError> {
    write_custom_inner(dir, draft, catalog).map_err(|e| e.relative_to(dir))
}

fn write_custom_inner(
    dir: &Path,
    draft: &CustomSystemDraft,
    catalog: &Catalog,
) -> Result<PathBuf, LibraryError> {
    let creating = catalog.custom(&draft.id).is_none();
    validate_custom(draft, catalog, creating).map_err(LibraryError::Definition)?;
    let text = definition_text(draft).map_err(LibraryError::Definition)?;
    if creating && crate::catalog::definition_count(dir) >= MAX_DEFINITION_FILES {
        return Err(LibraryError::Definition(
            DefinitionError::TooManyDefinitions,
        ));
    }
    fs::create_dir_all(dir).map_err(|e| io_error(dir, e))?;
    remove_stale_temporaries(dir, &draft.id);
    let target = dir.join(format!("{}.toml", draft.id));
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let temporary = dir.join(format!(
        "{TEMPORARY_PREFIX}{}{TEMPORARY_INFIX}{}-{}",
        draft.id,
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let written = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        let placed = if creating {
            // Never overwrites a file that appeared since the catalog was read (the user's own definition).
            match move_no_overwrite(&temporary, &target) {
                Ok(()) => Ok(()),
                Err(LibraryError::Io { source, .. }) => Err(source),
                Err(other) => Err(std::io::Error::other(other.to_string())),
            }
        } else {
            fs::rename(&temporary, &target)
        };
        placed?;
        sync_dir(dir);
        Ok::<(), std::io::Error>(())
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&temporary);
        return Err(io_error(&target, e));
    }
    Ok(target)
}

const TEMPORARY_PREFIX: &str = ".";
const TEMPORARY_INFIX: &str = ".tmp-";

/// Temporaries `.<id>.tmp-*` left by a process that died between the write and the move: never definitions.
fn remove_stale_temporaries(dir: &Path, id: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let prefix = format!("{TEMPORARY_PREFIX}{id}{TEMPORARY_INFIX}");
    for e in entries.flatten().take(MAX_RETIRED_READ * 4) {
        if e.file_name().to_string_lossy().starts_with(&prefix)
            && e.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Makes the new name durable (Unix: a directory can be synced; elsewhere nothing to do).
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(handle) = fs::File::open(dir) {
        let _ = handle.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Retirement {
    Removed,
    Replaced,
}

/// `<id>-<unix>.toml` (Removed) or `<id>-<unix>.replaced.toml` (Replaced); the only names `.retired/` accepts.
pub fn retired_file_name(id: &str, why: Retirement, unix: u64) -> String {
    match why {
        Retirement::Removed => format!("{id}-{unix}.toml"),
        Retirement::Replaced => format!("{id}-{unix}.replaced.toml"),
    }
}

/// Never deletes; refuses an existing target name. `unix` = the switch journal's (ADR 0025 §10.4), else now.
pub fn retire_custom(
    dir: &Path,
    id: &str,
    why: Retirement,
    unix: u64,
) -> Result<PathBuf, LibraryError> {
    retire_custom_inner(dir, id, why, unix).map_err(|e| e.relative_to(dir))
}

fn retire_custom_inner(
    dir: &Path,
    id: &str,
    why: Retirement,
    unix: u64,
) -> Result<PathBuf, LibraryError> {
    if !is_valid_id_syntax(id) {
        return Err(invalid(dir, "invalid system identifier"));
    }
    let from = dir.join(format!("{id}.toml"));
    if !is_regular_file(&from) {
        return Err(invalid(&from, "definition not found"));
    }
    let kept = retired_dir(dir);
    fs::create_dir_all(&kept).map_err(|e| io_error(&kept, e))?;
    let to = kept.join(retired_file_name(id, why, unix));
    move_no_overwrite(&from, &to)?;
    Ok(to)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetiredSystem {
    pub id: String,
    pub file: PathBuf,
    pub why: Retirement,
    pub retired_unix: u64,
}

/// Retired definitions (« Systèmes retirés » in the settings). The settings offer « Restaurer » for `Removed`
/// only (ADR 0025 §9); the switch undo restores a `Replaced` one.
pub fn retired_customs(dir: &Path) -> Vec<RetiredSystem> {
    let Ok(entries) = fs::read_dir(retired_dir(dir)) else {
        return Vec::new();
    };
    let mut names: Vec<(String, PathBuf)> = entries
        .flatten()
        .take(MAX_RETIRED_READ)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .collect();
    names.sort();
    let mut out: Vec<RetiredSystem> = names
        .into_iter()
        .filter_map(|(name, file)| {
            let (id, why, retired_unix) = parse_retired_name(&name)?;
            Some(RetiredSystem {
                id,
                file,
                why,
                retired_unix,
            })
        })
        .collect();
    out.sort_by(|a, b| (&a.id, a.retired_unix).cmp(&(&b.id, b.retired_unix)));
    out
}

/// Restores a retired definition to `<dir>/<id>.toml`. Like a creation, refused at the limit of definition files.
pub fn restore_custom(
    dir: &Path,
    retired: &Path,
    catalog: &Catalog,
) -> Result<PathBuf, LibraryError> {
    restore_custom_inner(dir, retired, catalog).map_err(|e| e.relative_to(dir))
}

fn restore_custom_inner(
    dir: &Path,
    retired: &Path,
    catalog: &Catalog,
) -> Result<PathBuf, LibraryError> {
    let kept = retired_dir(dir);
    let name = retired.file_name().and_then(|n| n.to_str());
    let Some((id, _, _)) = name.and_then(parse_retired_name) else {
        return Err(invalid(retired, "unknown retired file name"));
    };
    if retired.parent() != Some(kept.as_path()) {
        return Err(invalid(retired, "file outside the retired systems folder"));
    }
    if !is_regular_file(retired) {
        return Err(invalid(retired, "retired file not found"));
    }
    if catalog.system(&id).is_some() {
        return Err(invalid(
            retired,
            "an active system already has this identifier",
        ));
    }
    if crate::catalog::definition_count(dir) >= MAX_DEFINITION_FILES {
        return Err(LibraryError::Definition(
            DefinitionError::TooManyDefinitions,
        ));
    }
    let to = dir.join(format!("{id}.toml"));
    move_no_overwrite(retired, &to)?;
    Ok(to)
}

/// Entries examined at most by [`custom_games_on_disk`] (a folder the user may fill), and names per `.zip`.
const MAX_DISK_ENTRIES: usize = 200_000;
const MAX_ZIP_NAMES: usize = 10_000;
/// Depth below `roms/<id>/` at most (the scan's own bound is lower).
const MAX_DISK_DEPTH: usize = 32;

/// Uncertain-conflict deletion (ADR 0025 §9): files on disk under `<roms_root>/<id>/` (recursive, links never
/// followed) that the active custom definition `id` of `catalog` claims — one of its extensions, or a `.zip` or
/// `.7z` with such an entry —, sorted, at most `limit`. Disk only, never the rows. The UI refuses « Oublier ses jeux
/// et supprimer » while it is non-empty and shows the list. `Err` if `id` is not an active custom system, if
/// `roms/<id>/` or one of its sub-folders exists but cannot be listed or holds an unreadable entry, or if more than
/// [`MAX_DISK_ENTRIES`] entries are met (fail closed: never a partial list). Extra library roots are not read.
///
/// A `.zip` or `.7z` whose names cannot all be read (locked, damaged, encrypted header, listing too long, too many
/// entries…) may hold a game: it is in the list too. The user sees which file it is and moves it out of the folder,
/// whereas an `Err` would name one file at a time.
pub fn custom_games_on_disk(
    roms_root: &Path,
    catalog: &Catalog,
    id: &str,
    limit: usize,
) -> Result<Vec<PathBuf>, LibraryError> {
    custom_games_on_disk_bounded(roms_root, catalog, id, limit, MAX_DISK_ENTRIES)
        .map_err(|e| e.relative_to(roms_root))
}

fn custom_games_on_disk_bounded(
    roms_root: &Path,
    catalog: &Catalog,
    id: &str,
    limit: usize,
    max_entries: usize,
) -> Result<Vec<PathBuf>, LibraryError> {
    let system = catalog
        .system(id)
        .filter(|s| s.is_custom())
        .ok_or_else(|| LibraryError::UnknownSystem(id.to_owned()))?;
    let claims = |name: &str| {
        Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                system
                    .extensions
                    .iter()
                    .any(|e| e.eq_ignore_ascii_case(ext))
            })
    };
    // The smallest `limit` paths, whatever the order the file system lists them in.
    let mut found: std::collections::BTreeSet<PathBuf> = std::collections::BTreeSet::new();
    let mut seen = 0usize;
    let mut stack = vec![(roms_root.join(id), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        // Fail closed: a folder that cannot be listed may hold a claimed game, so « no game » would be a lie. Only
        // a missing folder (never created, or removed meanwhile) is an honest « nothing here ».
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(source) => return Err(LibraryError::Io { path: dir, source }),
        };
        for entry in entries {
            // Fail closed: an entry that cannot be read, or more entries than the bound, may hide a claimed game.
            let entry = entry.map_err(|source| LibraryError::Io {
                path: dir.clone(),
                source,
            })?;
            seen += 1;
            if seen > max_entries {
                return Err(LibraryError::Io {
                    path: dir,
                    source: std::io::Error::other("too many entries to list"),
                });
            }
            let path = entry.path();
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(source) => return Err(LibraryError::Io { path, source }),
            };
            if kind.is_dir() {
                if depth < MAX_DISK_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if kind.is_file() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let lower = name.to_ascii_lowercase();
                let hit = claims(&name)
                    || (lower.ends_with(".zip") && zip_may_hold_claimed(&path, &claims))
                    || (lower.ends_with(".7z") && sevenz_may_hold_claimed(&path, &claims));
                if hit {
                    found.insert(path);
                    if found.len() > limit {
                        found.pop_last();
                    }
                }
            }
        }
    }
    Ok(found.into_iter().collect())
}

/// `false` only if every name was read and none is claimed, or if the file is gone.
fn zip_may_hold_claimed(path: &Path, claims: &dyn Fn(&str) -> bool) -> bool {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) => return e.kind() != std::io::ErrorKind::NotFound,
    };
    let Ok(archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return true;
    };
    archive.len() > MAX_ZIP_NAMES
        || (0..archive.len()).any(|i| match archive.name_for_index(i) {
            Some(Ok(name)) => !name.ends_with('/') && claims(&name),
            _ => true,
        })
}

/// Same answer for a `.7z`.
fn sevenz_may_hold_claimed(path: &Path, claims: &dyn Fn(&str) -> bool) -> bool {
    match crate::archive::list_entries(path) {
        Ok(entries) => entries.iter().any(|e| e.is_file && claims(&e.name)),
        Err(crate::archive::ListError::Io(e)) => e.kind() != std::io::ErrorKind::NotFound,
        Err(_) => true,
    }
}

/// Display name proposed at creation: forbidden characters → « - », spaces collapsed, ≤ 64.
pub fn normalize_name(raw: &str) -> String {
    let mapped: String = raw
        .chars()
        .map(|c| if is_label_char(c) { c } else { '-' })
        .collect();
    let mut collapsed = String::with_capacity(mapped.len());
    for c in mapped.chars() {
        if c == ' ' && collapsed.ends_with(' ') {
            continue;
        }
        collapsed.push(c);
    }
    while collapsed.contains("..") {
        collapsed = collapsed.replace("..", ".");
    }
    let mut name: String = collapsed
        .trim_matches([' ', '.'])
        .chars()
        .take(MAX_NAME)
        .collect();
    // Cutting at 64 can leave a space or a dot at the end.
    name.truncate(name.trim_end_matches([' ', '.']).len());
    if name.is_empty() {
        "System".to_owned()
    } else {
        name
    }
}

pub fn proposed_id(database: Option<&str>, name: &str, taken: &dyn Fn(&str) -> bool) -> String {
    if let Some(id) = database.and_then(known_id) {
        return id.to_owned();
    }
    let base = database
        .map(|d| reduce(d, true))
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| reduce(name, false));
    let base = if base.is_empty() {
        "custom".to_owned()
    } else {
        base
    };
    let mut candidate = base.clone();
    let mut n = 1u32;
    while taken(&candidate) || candidate == ARCADE_ID || is_reserved_id(&candidate, database) {
        n += 1;
        let suffix = n.to_string();
        let keep = MAX_ID - suffix.len();
        candidate = format!("{}{suffix}", &base[..base.len().min(keep)]);
    }
    candidate
}

/// Table ids are reserved to their own database: `proposed_id` / `validate_custom` treat them as taken otherwise.
pub fn known_id(database: &str) -> Option<&'static str> {
    let table = table();
    table
        .by_database
        .get(database)
        .map(|&i| table.machines[i].id.as_str())
}

pub fn is_reserved_id(id: &str, database: Option<&str>) -> bool {
    is_forbidden_id(id) || (table().ids.contains(id) && database.and_then(known_id) != Some(id))
}

/// Local DAT file stem: the database name, forbidden characters → « _ » (table exceptions, ADR 0025 §2).
pub fn dat_file_stem(database: &str) -> String {
    let mut stem: String = database
        .chars()
        .map(|c| if is_label_char(c) { c } else { '_' })
        .collect();
    // `CON`, `NUL.txt`, `COM1`…: a reserved device name gets a stable `_` prefix.
    if is_windows_device_name(&stem) {
        stem.insert(0, '_');
    }
    while stem.contains("..") {
        stem = stem.replace("..", "._");
    }
    // A space or a dot at either end is not kept by Windows.
    let mut chars: Vec<char> = stem.chars().collect();
    if let Some(first) = chars.first_mut()
        && (*first == ' ' || *first == '.')
    {
        *first = '_';
    }
    if let Some(last) = chars.last_mut()
        && (*last == ' ' || *last == '.')
    {
        *last = '_';
    }
    chars.into_iter().collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MachineTier {
    Cartridge,
    Disc,
    Computer,
    Arcade,
}

pub fn known_tier(database: &str) -> Option<MachineTier> {
    let table = table();
    table
        .by_database
        .get(database)
        .map(|&i| table.machines[i].tier)
}

/// Lower-cased, `[a-z0-9]{1,8}`, minus archives, playlists and 8.0 disc extensions (`bin` kept when it is the
/// only disc-like extension of the core).
pub fn cartridge_extensions(core_extensions: &[String]) -> Vec<String> {
    let mut lower: Vec<String> = Vec::new();
    for ext in core_extensions {
        let ext = ext.to_ascii_lowercase();
        if is_valid_extension(&ext) && !lower.contains(&ext) {
            lower.push(ext);
        }
    }
    let other_disc = lower
        .iter()
        .any(|e| e != "bin" && DISC_EXTENSIONS_8_0.contains(&e.as_str()));
    lower
        .into_iter()
        .filter(|e| {
            !ARCHIVE_EXTENSIONS.contains(&e.as_str())
                && !PLAYLIST_EXTENSIONS.contains(&e.as_str())
                && (!DISC_EXTENSIONS_8_0.contains(&e.as_str()) || (e == "bin" && !other_disc))
        })
        .collect()
}

/// Those of [`CUSTOM_DISC_EXTENSIONS`] the core announces (any case), in that order; empty: no machine with CDs.
pub fn disc_extensions(core_extensions: &[String]) -> Vec<String> {
    CUSTOM_DISC_EXTENSIONS
        .iter()
        .filter(|ext| core_extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
        .map(|ext| (*ext).to_owned())
        .collect()
}

/// Those a computer may declare among the ones its core reports (any case): no archive, no playlist, no CD format, no
/// list of paths. `img` is kept, and `bin` too unless the core also reports `cue`.
pub fn computer_extensions(reported: &[String]) -> Vec<String> {
    let cds = reported.iter().any(|e| e.eq_ignore_ascii_case("cue"));
    let mut kept: Vec<String> = Vec::new();
    for ext in reported {
        let ext = ext.to_ascii_lowercase();
        let e = ext.as_str();
        let disk = e == "img" || (e == "bin" && !cds);
        let foreign = ARCHIVE_EXTENSIONS.contains(&e)
            || PLAYLIST_EXTENSIONS.contains(&e)
            || PATH_LIST_EXTENSIONS.contains(&e)
            || (DISC_EXTENSIONS_8_0.contains(&e) && !disk);
        if is_valid_extension(e) && !foreign && !kept.contains(&ext) {
            kept.push(ext);
        }
    }
    kept
}

/// Copy of `emu_assets`' private rule (equality checked by an emu-ui test).
pub fn is_safe_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|c| {
            !c.is_empty() && c.trim() == c && !c.ends_with('.') && !is_windows_device_name(c)
        })
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DefinitionError {
    #[error("invalid syntax: {0}")]
    Syntax(String),
    #[error("definition too large")]
    TooLarge,
    #[error("not a regular file")]
    NotRegularFile,
    #[error("format {0} is newer than this version")]
    NewerFormat(u32),
    #[error("unsupported rendering: {0}")]
    UnsupportedRender(String),
    #[error("invalid identifier")]
    InvalidId,
    #[error("reserved identifier")]
    ReservedId,
    #[error("the identifier is not the file name")]
    IdNotFileName,
    #[error("identifier already taken")]
    DuplicateId,
    #[error("identification database already taken")]
    DuplicateDatabase,
    #[error("invalid name")]
    InvalidName,
    #[error("invalid database name")]
    InvalidDatabase,
    #[error("no extension")]
    NoExtension,
    #[error("invalid extension: {0}")]
    InvalidExtension(String),
    #[error("forbidden extension: {0}")]
    ForbiddenExtension(String),
    #[error("unsupported DAT source: {0}")]
    UnsupportedDat(String),
    #[error("no core")]
    NoCore,
    #[error("too many cores")]
    TooManyCores,
    #[error("invalid core: {0}")]
    InvalidCore(String),
    #[error("invalid origin")]
    InvalidOrigin,
    #[error("firmware path refused: {0}")]
    UnsafeFirmwarePath(String),
    #[error("too many firmware files")]
    TooManyFirmware,
    /// Another kind of machine, added before 8.5, has the id of the arcade machine: its name.
    #[error("the arcade identifier is already taken by the machine {0}")]
    ArcadeIdTaken(String),
    #[error("not allowed for the arcade machine: {0}")]
    NotForArcade(&'static str),
    #[error("too many definitions: file ignored")]
    TooManyDefinitions,
}
