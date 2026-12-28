//! Export and import of an added machine (design 8.4 §7): the text of a `<id>.emu-rust.toml` and what it changes in
//! the settings. Pure: no file is read or written here. An imported file is hostile data: one wrong entry refuses all
//! of it.

use std::collections::{BTreeMap, BTreeSet};

use emu_library::{
    Catalog, CustomSystemDraft, DefinitionError, arcade_cores, custom_text, parse_bounded_toml,
    parse_custom,
};
use emu_runtime::{JoypadButton, MAX_PORTS};
use serde::de::IntoDeserializer;
use serde::{Deserialize, Serialize};
use winit::keyboard::KeyCode;

use crate::config::Config;
use crate::gamepad::{PadButton, retropad_from_name, retropad_name};
use crate::keyboard::{KeyMap, is_modifier_key};
use crate::lang::Lang;
use crate::library::text::definition_error;
use crate::ui::text::is_format_char;

/// The reader of the file must not read more.
pub(crate) const MAX_FILE_SIZE: usize = 256 * 1024;
const KIND: &str = "emu-rust-machine";
/// Format of the file itself (the « envelope »); its definition has its own.
const FORMAT: u32 = 1;
/// The envelope of a computer: an 8.5 then says « newer version » instead of « damaged file ».
const COMPUTER_FORMAT: u32 = 2;
/// A pad button that does nothing, in `config.toml` as here.
const UNBOUND: &str = "none";
/// Per core.
const MAX_KEYS: usize = 256;
const MAX_PAD_BUTTONS: usize = 32;
const MAX_OPTIONS: usize = 512;
const MAX_OPTION_KEY: usize = 128;
const MAX_OPTION_VALUE: usize = 256;

/// What a file holds, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MachineFile {
    pub draft: CustomSystemDraft,
    /// Only the cores of the definition the file has settings for.
    pub cores: BTreeMap<String, CoreSettings>,
}

/// Settings of a machine under one core. Empty or `None`: the file says nothing of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CoreSettings {
    pub keys: Option<KeyMap>,
    pub pad: BTreeMap<String, String>,
    /// Shared by every machine of the core.
    pub options: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum TransferError {
    /// Export only.
    #[error("not an added machine")]
    UnknownMachine,
    #[error("larger than {MAX_FILE_SIZE} bytes")]
    TooLarge,
    #[error("not a machine file")]
    NotMachineFile,
    #[error("format {0} is newer than this version")]
    NewerFormat(u32),
    #[error("text is not UTF-8")]
    NotUtf8,
    #[error("format missing or invalid")]
    NoFormat,
    #[error("invalid syntax: {0}")]
    Syntax(String),
    #[error("invalid definition: {}", shown(&.0.to_string(), MAX_MESSAGE))]
    Definition(DefinitionError),
    /// Settings for a core the definition does not list.
    #[error("not a core of this machine: {0}")]
    UnknownCore(String),
    /// Section and core.
    #[error("too many entries: {0}")]
    TooManyEntries(String),
    #[error("unknown key: {0}")]
    UnknownKey(String),
    /// Ctrl, Alt or Super: kept for the shortcuts.
    #[error("key reserved for shortcuts: {0}")]
    ModifierKey(String),
    #[error("key bound twice: {0}")]
    DuplicateKey(String),
    #[error("unknown port: {0}")]
    UnknownPort(i64),
    #[error("unknown button: {0}")]
    UnknownButton(String),
    #[error("invalid option: {0}")]
    InvalidOption(String),
}

const MAX_MESSAGE: usize = 200;
const MAX_QUOTED: usize = 64;

/// The file, table by table.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    kind: String,
    format: u32,
    definition: toml::Table,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    keyboard: BTreeMap<String, Vec<RawKey>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    gamepad: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    options: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKey {
    key: String,
    port: i64,
    button: String,
}

/// Untrusted text for a message: at most `max` characters, none that breaks the line or changes its direction.
fn shown(text: &str, max: usize) -> String {
    text.chars().filter(|c| !is_unsafe(*c)).take(max).collect()
}

fn is_unsafe(c: char) -> bool {
    c.is_control() || is_format_char(c) || matches!(c, '\u{2028}' | '\u{2029}')
}

/// Why a definition is refused, safe to show; translated for the refusals of the arcade machine alone.
pub(crate) fn shown_cause(l: Lang, error: &DefinitionError) -> String {
    shown(&definition_error(l, error), MAX_MESSAGE)
}

fn quoted(text: &str) -> String {
    shown(text, MAX_QUOTED)
}

fn syntax(message: &str) -> TransferError {
    TransferError::Syntax(shown(&message.replace('\n', " "), MAX_MESSAGE))
}

/// `toml` alone can overflow the stack on a small hostile file.
fn bounded_table(text: &str) -> Result<toml::Table, TransferError> {
    parse_bounded_toml(text).map_err(|e| match e {
        DefinitionError::Syntax(message) => syntax(&message),
        other => TransferError::Definition(other),
    })
}

/// Profile of the keys and of the pad buttons: the one `keyboard::profile_key_for` gives an added machine.
fn profile(core: &str, id: &str) -> String {
    format!("{core}@{id}")
}

fn is_option_key(key: &str) -> bool {
    (1..=MAX_OPTION_KEY).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

fn is_option_value(value: &str) -> bool {
    value.chars().count() <= MAX_OPTION_VALUE && !value.chars().any(is_unsafe)
}

/// A folder of this computer, even quoted, after a prefix (`dir=/home/x`, `file:///x`), relative (`../x`) or through a
/// name (`~x/`, `$HOME/`, `${HOME}/`, `%APPDATA%\`); not `50Hz/60Hz`.
fn holds_path(value: &str) -> bool {
    const SEPARATORS: [char; 2] = ['/', '\\'];
    value.match_indices(SEPARATORS).any(|(i, _)| {
        let before = &value[..i];
        let starts_word = before
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || "\"'=;,([{<>|".contains(c));
        let goes_on = value[i + 1..].starts_with(|c: char| !c.is_whitespace());
        let part = before.rsplit(SEPARATORS).next().unwrap_or(before);
        (starts_word && goes_on) || before.ends_with(':') || names_folder(part)
    })
}

/// `part`, just before a separator, ends with `..`, `~`, `~name`, `$NAME`, `${NAME}` or `%NAME%`.
fn names_folder(part: &str) -> bool {
    // `:` for the `$env:NAME` of PowerShell.
    let is_name = |s: &str| {
        s.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && s.chars().all(|c| c.is_alphanumeric() || "_-.:".contains(c))
    };
    let home = part.rsplit_once('~');
    let variable = part.rsplit_once('$');
    let percent = part
        .strip_suffix('%')
        .and_then(|rest| rest.rsplit_once('%'));
    part.ends_with("..")
        || home.is_some_and(|(before, user)| {
            !before.ends_with(char::is_alphanumeric) && (user.is_empty() || is_name(user))
        })
        || variable.is_some_and(|(_, name)| {
            is_name(name) || (name.starts_with('{') && name.ends_with('}'))
        })
        || percent.is_some_and(|(_, name)| is_name(name))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeftOutKind {
    Key,
    Button,
    Option,
}

/// An entry that is not in the file: its name, safe to show, never what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LeftOut {
    pub kind: LeftOutKind,
    pub core: String,
    pub name: String,
}

/// What [`export`] gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Exported {
    pub text: String,
    /// The options, keys and pad buttons of the machine that are not in the file, each one once.
    pub left_out: Vec<LeftOut>,
}

/// The file of the added machine `id`: its definition, its keys, its pad buttons and the options of its cores, but
/// not the entries [`parse`] would refuse, nor an option that holds a path.
pub(crate) fn export(
    catalog: &Catalog,
    config: &Config,
    id: &str,
) -> Result<Exported, TransferError> {
    let mut draft =
        CustomSystemDraft::from_custom(catalog, id).ok_or(TransferError::UnknownMachine)?;
    // « Ne plus avertir » is about the BIOS files of this computer.
    draft.ignored_firmware.clear();
    let definition = custom_text(&draft).map_err(TransferError::Definition)?;
    let mut raw = RawFile {
        kind: KIND.to_owned(),
        format: if draft.computer {
            COMPUTER_FORMAT
        } else {
            FORMAT
        },
        definition: bounded_table(&definition)?,
        keyboard: BTreeMap::new(),
        gamepad: BTreeMap::new(),
        options: BTreeMap::new(),
    };
    let mut left_out: Vec<LeftOut> = Vec::new();
    for core in &draft.cores {
        let mut leave = |kind, name| {
            let entry = LeftOut {
                kind,
                core: core.clone(),
                name,
            };
            // A key may serve two players.
            if !left_out.contains(&entry) {
                left_out.push(entry);
            }
        };
        let profile = profile(core, id);
        if let Some(map) = config.input.keyboard.get(&profile)
            && let Some(keys) = raw_keys(map, |name| leave(LeftOutKind::Key, name))
        {
            raw.keyboard.insert(core.clone(), keys);
        }
        if let Some(table) = config.input.gamepad.bindings.get(&profile) {
            raw.gamepad.insert(
                core.clone(),
                known_buttons(table, |name| leave(LeftOutKind::Button, name)),
            );
        }
        if let Some(options) = config.core_options.get(core) {
            raw.options.insert(
                core.clone(),
                portable_options(options, |name| leave(LeftOutKind::Option, name)),
            );
        }
    }
    raw.gamepad.retain(|_, table| !table.is_empty());
    raw.options.retain(|_, table| !table.is_empty());
    let text = toml::to_string(&raw).map_err(|e| syntax(&e.to_string()))?;
    // Never a file the other computer would refuse.
    parse(text.as_bytes())?;
    Ok(Exported { text, left_out })
}

/// Bindings of `map` a file may have; the other keys go to `leave`. `None`: nothing is left of a table that had
/// some, and an empty one would unbind every key of the other computer.
fn raw_keys(map: &KeyMap, mut leave: impl FnMut(String)) -> Option<Vec<RawKey>> {
    let mut keys = Vec::new();
    for (key, port, button) in map.bindings() {
        let name = format!("{key:?}");
        match i64::try_from(*port) {
            Ok(port) if !is_modifier_key(*key) => keys.push(RawKey {
                key: name,
                port,
                button: button.name().to_owned(),
            }),
            _ => leave(name),
        }
    }
    (map.bindings().is_empty() || !keys.is_empty()).then_some(keys)
}

/// The entries `PadMap::from_config` uses, under their exact names: it ignores the others.
fn known_buttons(
    table: &BTreeMap<String, String>,
    mut leave: impl FnMut(String),
) -> BTreeMap<String, String> {
    let exact = |physical: &str, target: &str| {
        let button = PadButton::from_config_name(physical)?;
        let target = if target.trim().eq_ignore_ascii_case(UNBOUND) {
            UNBOUND
        } else {
            retropad_name(retropad_from_name(target)?)
        };
        Some((button.config_name().to_owned(), target.to_owned()))
    };
    let mut known = BTreeMap::new();
    for (physical, target) in table {
        match exact(physical, target) {
            Some((button, target)) => {
                known.insert(button, target);
            }
            None => leave(quoted(physical)),
        }
    }
    known
}

fn portable_options(
    options: &BTreeMap<String, String>,
    mut leave: impl FnMut(String),
) -> BTreeMap<String, String> {
    let mut portable = BTreeMap::new();
    for (key, value) in options {
        if is_option_key(key) && is_option_value(value) && !holds_path(value) {
            portable.insert(key.clone(), value.clone());
        } else {
            leave(quoted(key));
        }
    }
    portable
}

/// Checks a whole file, a regular one the caller read up to [`MAX_FILE_SIZE`] bytes. Not checked: what needs the
/// catalog of this computer (see [`parse_custom`]), and whether a core knows an option.
pub(crate) fn parse(bytes: &[u8]) -> Result<MachineFile, TransferError> {
    if bytes.len() > MAX_FILE_SIZE {
        return Err(TransferError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| TransferError::NotUtf8)?;
    let table = bounded_table(text)?;
    if table.get("kind").and_then(toml::Value::as_str) != Some(KIND) {
        return Err(TransferError::NotMachineFile);
    }
    // Before the unknown keys: a newer format may have some.
    let envelope = match table.get("format").and_then(toml::Value::as_integer) {
        Some(n) if n == i64::from(FORMAT) => FORMAT,
        Some(n) if n == i64::from(COMPUTER_FORMAT) => COMPUTER_FORMAT,
        Some(n) if n > i64::from(COMPUTER_FORMAT) => {
            return Err(TransferError::NewerFormat(
                u32::try_from(n).unwrap_or(u32::MAX),
            ));
        }
        _ => return Err(TransferError::NoFormat),
    };
    let raw: RawFile = table.try_into().map_err(|e| syntax(e.message()))?;
    let definition = toml::to_string(&raw.definition).map_err(|e| syntax(&e.to_string()))?;
    let mut draft = parse_custom(&definition).map_err(|e| match e {
        DefinitionError::NewerFormat(n) => TransferError::NewerFormat(n),
        other => TransferError::Definition(other),
    })?;
    // No version writes a computer in the first envelope.
    if draft.computer && envelope == FORMAT {
        return Err(TransferError::NoFormat);
    }
    // A choice made for another computer, see `export`.
    draft.ignored_firmware.clear();

    let check_section = |section: &str, core: &String, count: usize, max: usize| {
        if !draft.cores.contains(core) {
            return Err(TransferError::UnknownCore(quoted(core)));
        }
        if count > max {
            return Err(TransferError::TooManyEntries(format!("{section}.{core}")));
        }
        Ok(())
    };
    let mut cores: BTreeMap<String, CoreSettings> = BTreeMap::new();
    for (core, keys) in raw.keyboard {
        check_section("keyboard", &core, keys.len(), MAX_KEYS)?;
        cores.entry(core).or_default().keys = Some(key_map(&keys)?);
    }
    for (core, pad) in raw.gamepad {
        check_section("gamepad", &core, pad.len(), MAX_PAD_BUTTONS)?;
        check_pad(&pad)?;
        cores.entry(core).or_default().pad = pad;
    }
    for (core, options) in raw.options {
        check_section("options", &core, options.len(), MAX_OPTIONS)?;
        check_options(&options)?;
        cores.entry(core).or_default().options = options;
    }
    Ok(MachineFile { draft, cores })
}

/// Unlike the keys of `config.toml`, where a wrong binding is skipped, nothing is let through.
fn key_map(keys: &[RawKey]) -> Result<KeyMap, TransferError> {
    let mut map = KeyMap::default();
    for raw in keys {
        let key = key_code(&raw.key).ok_or_else(|| TransferError::UnknownKey(quoted(&raw.key)))?;
        if is_modifier_key(key) {
            return Err(TransferError::ModifierKey(quoted(&raw.key)));
        }
        let port = usize::try_from(raw.port)
            .ok()
            .filter(|p| *p < MAX_PORTS)
            .ok_or(TransferError::UnknownPort(raw.port))?;
        let button = JoypadButton::from_name(&raw.button)
            .filter(|b| b.name() == raw.button)
            .ok_or_else(|| TransferError::UnknownButton(quoted(&raw.button)))?;
        if map.bindings().iter().any(|(k, _, _)| *k == key) {
            return Err(TransferError::DuplicateKey(quoted(&raw.key)));
        }
        map.bind(key, port, button);
    }
    Ok(map)
}

/// Exact names only: `config.toml` also takes other spellings, two of which could name one button.
fn check_pad(pad: &BTreeMap<String, String>) -> Result<(), TransferError> {
    for (physical, target) in pad {
        let button = PadButton::from_config_name(physical);
        if button.is_none_or(|b| b.config_name() != physical) {
            return Err(TransferError::UnknownButton(quoted(physical)));
        }
        let known = retropad_from_name(target).is_some_and(|b| retropad_name(b) == target);
        if !known && target != UNBOUND {
            return Err(TransferError::UnknownButton(quoted(target)));
        }
    }
    Ok(())
}

fn check_options(options: &BTreeMap<String, String>) -> Result<(), TransferError> {
    match options
        .iter()
        .find(|(key, value)| !is_option_key(key) || !is_option_value(value))
    {
        Some((key, _)) => Err(TransferError::InvalidOption(quoted(key))),
        None => Ok(()),
    }
}

fn key_code(name: &str) -> Option<KeyCode> {
    KeyCode::deserialize(IntoDeserializer::<serde::de::value::Error>::into_deserializer(name)).ok()
}

/// The answer when a computer already has settings for the machine or for its core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keep {
    Mine,
    File,
}

/// The cores of a machine replaced by a file: `mine` first, in their order, since the saves are in the folder of the
/// core. The arcade machine has its own order.
pub(crate) fn united_cores(arcade: bool, mine: Vec<String>, theirs: Vec<String>) -> Vec<String> {
    let all = mine.into_iter().chain(theirs);
    if arcade {
        return all.fold(Vec::new(), |cores, core| arcade_cores(&cores, &core));
    }
    let mut seen = BTreeSet::new();
    all.filter(|core| seen.insert(core.clone())).collect()
}

/// `config` with the settings of `file`: the one to save. What the file does not mention never changes.
/// `shared_cores`: the cores another machine, official or added, uses too.
///
/// `Keep::Mine` decides table by table (the keys, the pad buttons, the options of a core): one with any entry here
/// stays whole, without the entries only the file has; one never set here is taken from the file, except the options
/// of a shared core. `Keep::File` replaces the keys and the pad buttons, but only the options the file names: the
/// others may serve another machine of the core.
///
/// There is something to ask the user exactly when the two answers give different results.
pub(crate) fn merged(
    config: &Config,
    file: &MachineFile,
    shared_cores: &BTreeSet<String>,
    keep: Keep,
) -> Config {
    let mut config = config.clone();
    for (core, settings) in &file.cores {
        let profile = profile(core, &file.draft.id);
        if let Some(keys) = &settings.keys
            && (keep == Keep::File || !config.input.keyboard.contains_key(&profile))
        {
            config.set_keymap(&profile, keys.clone());
        }
        let bindings = &mut config.input.gamepad.bindings;
        if !settings.pad.is_empty() && (keep == Keep::File || never_set(bindings, &profile)) {
            bindings.insert(profile, settings.pad.clone());
        }
        let options = &mut config.core_options;
        let free = !shared_cores.contains(core) && never_set(options, core);
        if !settings.options.is_empty() && (keep == Keep::File || free) {
            options
                .entry(core.clone())
                .or_default()
                .extend(settings.options.clone());
        }
    }
    config
}

fn never_set(tables: &BTreeMap<String, BTreeMap<String, String>>, key: &str) -> bool {
    tables.get(key).is_none_or(BTreeMap::is_empty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use emu_runtime::JoypadButton;
    use winit::keyboard::KeyCode;

    fn left(kind: LeftOutKind, core: &str, name: &str) -> LeftOut {
        let (core, name) = (core.to_owned(), name.to_owned());
        LeftOut { kind, core, name }
    }

    const LYNX: &str = r#"format = 1
render = "software"

[system]
id = "lynx"
name = "Atari Lynx"
database = "Atari - Lynx"
extensions = ["lnx", "o"]
dat = ["no-intro"]

[cores]
list = ["handy", "mednafen_lynx"]
ignored_firmware = []

[origin]
core = "handy"
info_name = "Atari - Lynx (Handy)"
created_by = "8.4.0"
created_unix = 1764028800
"#;

    const PC_ENGINE_CD: &str = r#"format = 2
render = "software"

[system]
id = "pcenginecd"
name = "PC Engine CD"
database = "NEC - PC Engine CD - TurboGrafx-CD"
extensions = ["cue", "chd"]
dat = ["redump"]

[cores]
list = ["mednafen_pce_fast"]
ignored_firmware = []

[origin]
core = "mednafen_pce_fast"
created_by = "8.4.0"
created_unix = 1764028800
"#;

    /// The catalog of a data folder where both machines were added.
    fn catalog() -> Catalog {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("lynx.toml"), LYNX).unwrap();
        std::fs::write(dir.path().join("pcenginecd.toml"), PC_ENGINE_CD).unwrap();
        let load = Catalog::load(dir.path());
        assert!(load.problems.is_empty(), "{:?}", load.problems);
        load.catalog
    }

    fn table(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    /// Keys, buttons and options of the two machines.
    fn my_config() -> Config {
        let mut config = Config::default();
        config.set_keymap(
            "handy@lynx",
            KeyMap::new(vec![
                (KeyCode::KeyX, 0, JoypadButton::A),
                (KeyCode::Numpad3, 1, JoypadButton::Start),
            ]),
        );
        config.input.gamepad.bindings.insert(
            "handy@lynx".into(),
            table(&[("south", "a"), ("dpad_up", "none")]),
        );
        config
            .core_options
            .insert("handy".into(), table(&[("handy_rot", "90")]));
        config.set_keymap(
            "mednafen_pce_fast@pcenginecd",
            KeyMap::new(vec![(KeyCode::KeyC, 0, JoypadButton::B)]),
        );
        config.core_options.insert(
            "mednafen_pce_fast".into(),
            table(&[("pce_fast_cdspeed", "2"), ("pce_fast_hoverscan", "352")]),
        );
        config
    }

    #[test]
    fn the_file_of_a_machine_holds_its_definition_keys_and_options() {
        let text = export(&catalog(), &my_config(), "lynx").unwrap().text;
        let got: toml::Table = toml::from_str(&text).unwrap();
        let mut expected: toml::Table = toml::from_str(
            r#"
kind = "emu-rust-machine"
format = 1
[[keyboard.handy]]
key = "KeyX"
port = 0
button = "a"
[[keyboard.handy]]
key = "Numpad3"
port = 1
button = "start"
[gamepad.handy]
south = "a"
dpad_up = "none"
[options.handy]
handy_rot = "90"
"#,
        )
        .unwrap();
        let definition: toml::Table = toml::from_str(LYNX).unwrap();
        expected.insert("definition".into(), definition.into());
        assert_eq!(got, expected);
    }

    #[test]
    fn a_cartridge_machine_comes_back_on_another_computer() {
        let text = export(&catalog(), &my_config(), "lynx").unwrap().text;
        let file = parse(text.as_bytes()).unwrap();
        assert_eq!(custom_text(&file.draft).unwrap(), LYNX);
        let config = merged(&Config::default(), &file, &BTreeSet::new(), Keep::File);

        let mut expected = Config::default();
        expected.set_keymap(
            "handy@lynx",
            KeyMap::new(vec![
                (KeyCode::KeyX, 0, JoypadButton::A),
                (KeyCode::Numpad3, 1, JoypadButton::Start),
            ]),
        );
        expected.input.gamepad.bindings.insert(
            "handy@lynx".into(),
            table(&[("south", "a"), ("dpad_up", "none")]),
        );
        expected
            .core_options
            .insert("handy".into(), table(&[("handy_rot", "90")]));
        assert_eq!(config, expected);
    }

    #[test]
    fn a_cd_machine_comes_back_on_another_computer() {
        let text = export(&catalog(), &my_config(), "pcenginecd").unwrap().text;
        let file = parse(text.as_bytes()).unwrap();
        assert!(file.draft.is_disc());
        assert_eq!(custom_text(&file.draft).unwrap(), PC_ENGINE_CD);
        let config = merged(&Config::default(), &file, &BTreeSet::new(), Keep::Mine);

        let mut expected = Config::default();
        expected.set_keymap(
            "mednafen_pce_fast@pcenginecd",
            KeyMap::new(vec![(KeyCode::KeyC, 0, JoypadButton::B)]),
        );
        expected.core_options.insert(
            "mednafen_pce_fast".into(),
            table(&[("pce_fast_cdspeed", "2"), ("pce_fast_hoverscan", "352")]),
        );
        assert_eq!(config, expected);
    }

    /// A machine file written by hand.
    const FILE: &str = r#"kind = "emu-rust-machine"
format = 1

[definition]
format = 1
render = "software"

[definition.system]
id = "lynx"
name = "Atari Lynx"
database = "Atari - Lynx"
extensions = ["lnx", "o"]
dat = ["no-intro"]

[definition.cores]
list = ["handy", "mednafen_lynx"]

[definition.origin]
core = "handy"
created_by = "8.4.0"
created_unix = 1764028800

[[keyboard.handy]]
key = "KeyX"
port = 0
button = "a"

[gamepad.handy]
south = "b"

[options.handy]
handy_rot = "270"
handy_new = "on"
"#;

    /// A computer that already has this machine, others, and settings of its own.
    fn busy_config() -> Config {
        let mut config = my_config();
        config.video.scale = 5;
        config.library.roots = vec!["games".into()];
        config.set_keymap("default", KeyMap::genesis_default());
        config.set_keymap("handy@other", KeyMap::snes_default());
        config.input.pad_device = table(&[("swanstation", "dualshock")]);
        config.core_options.insert(
            "handy".into(),
            table(&[("handy_rot", "90"), ("handy_mine", "1")]),
        );
        config.custom_systems.works_for_me = ["handy@lynx".to_owned()].into();
        config
    }

    #[test]
    fn keeping_mine_changes_nothing_already_set() {
        let file = parse(FILE.as_bytes()).unwrap();
        assert_eq!(
            merged(&busy_config(), &file, &BTreeSet::new(), Keep::Mine),
            busy_config()
        );
    }

    #[test]
    fn keeping_mine_still_takes_what_was_never_set() {
        let file = parse(FILE.as_bytes()).unwrap();
        let mut before = busy_config();
        before.input.gamepad.bindings.clear();
        let mut expected = before.clone();
        expected
            .input
            .gamepad
            .bindings
            .insert("handy@lynx".into(), table(&[("south", "b")]));
        assert_eq!(
            merged(&before, &file, &BTreeSet::new(), Keep::Mine),
            expected
        );
    }

    #[test]
    fn taking_the_file_changes_this_machine_and_its_core_only() {
        let file = parse(FILE.as_bytes()).unwrap();
        let mut expected = busy_config();
        expected.set_keymap(
            "handy@lynx",
            KeyMap::new(vec![(KeyCode::KeyX, 0, JoypadButton::A)]),
        );
        expected
            .input
            .gamepad
            .bindings
            .insert("handy@lynx".into(), table(&[("south", "b")]));
        expected.core_options.insert(
            "handy".into(),
            table(&[
                ("handy_mine", "1"),
                ("handy_new", "on"),
                ("handy_rot", "270"),
            ]),
        );
        assert_eq!(
            merged(&busy_config(), &file, &BTreeSet::new(), Keep::File),
            expected
        );
    }

    #[test]
    fn a_file_without_settings_changes_none() {
        let bare = FILE.split("[[keyboard").next().unwrap();
        let file = parse(bare.as_bytes()).unwrap();
        assert_eq!(
            merged(&busy_config(), &file, &BTreeSet::new(), Keep::File),
            busy_config()
        );
    }

    /// `FILE` with one change.
    fn altered(from: &str, to: &str) -> String {
        assert!(FILE.contains(from), "{from}");
        FILE.replacen(from, to, 1)
    }

    /// `count` entries of a table, under names `name` makes.
    fn many(count: usize, name: impl Fn(usize) -> String) -> String {
        (0..count).map(|i| format!("{} = 'b'\n", name(i))).collect()
    }

    #[test]
    fn one_wrong_entry_refuses_the_whole_file() {
        use TransferError as E;
        let key = |name: &str, port: &str| {
            format!("[[keyboard.handy]]\nkey = '{name}'\nport = {port}\nbutton = 'b'\n")
        };
        let pad = r#"south = "b""#;
        let option = r#"handy_rot = "270""#;
        let gamepad = "[gamepad.handy]";
        let cases = [
            (
                "kind",
                altered("emu-rust-machine", "other"),
                E::NotMachineFile,
            ),
            (
                "no kind",
                altered("kind = \"emu-rust-machine\"\n", ""),
                E::NotMachineFile,
            ),
            (
                "newer",
                altered("format = 1\n\n[def", "format = 3\n\n[def"),
                E::NewerFormat(3),
            ),
            (
                "far newer",
                altered(
                    "format = 1\n\n[def",
                    "format = 9223372036854775807\nnew = 1\n[def",
                ),
                E::NewerFormat(u32::MAX),
            ),
            (
                "definition",
                altered(r#"id = "lynx""#, r#"id = "../lynx""#),
                E::Definition(DefinitionError::InvalidId),
            ),
            (
                "newer definition",
                altered("format = 1\nrender", "format = 5\nrender"),
                E::NewerFormat(5),
            ),
            (
                "computer in the first envelope",
                altered("format = 1\nrender", "format = 4\nrender"),
                E::NoFormat,
            ),
            (
                "keys core",
                altered("[[keyboard.handy", "[[keyboard.gone"),
                E::UnknownCore("gone".into()),
            ),
            (
                "pad core",
                altered("[gamepad.handy", "[gamepad.gone"),
                E::UnknownCore("gone".into()),
            ),
            (
                "options core",
                altered("[options.handy", "[options.gone"),
                E::UnknownCore("gone".into()),
            ),
            (
                "key",
                altered("KeyX", "KeyXX"),
                E::UnknownKey("KeyXX".into()),
            ),
            ("port", altered("port = 0", "port = 2"), E::UnknownPort(2)),
            (
                "low port",
                altered("port = 0", "port = -1"),
                E::UnknownPort(-1),
            ),
            (
                "button",
                altered(r#"button = "a""#, "button = 'turbo'"),
                E::UnknownButton("turbo".into()),
            ),
            (
                "same key",
                altered(gamepad, &format!("{}{gamepad}", key("KeyX", "1"))),
                E::DuplicateKey("KeyX".into()),
            ),
            (
                "too many keys",
                altered(
                    gamepad,
                    &format!("{}{gamepad}", key("KeyX", "0").repeat(256)),
                ),
                E::TooManyEntries("keyboard.handy".into()),
            ),
            (
                "pad button",
                altered(pad, "turbo = 'b'"),
                E::UnknownButton("turbo".into()),
            ),
            (
                "pad spelling",
                altered(pad, "South = 'b'"),
                E::UnknownButton("South".into()),
            ),
            (
                "pad target",
                altered(pad, "south = 'turbo'"),
                E::UnknownButton("turbo".into()),
            ),
            (
                "too many pad buttons",
                altered(pad, &many(33, |i| format!("b{i}"))),
                E::TooManyEntries("gamepad.handy".into()),
            ),
            (
                "option key",
                altered(option, "'handy rot' = '270'"),
                E::InvalidOption("handy rot".into()),
            ),
            (
                "empty option key",
                altered(option, "'' = '270'"),
                E::InvalidOption(String::new()),
            ),
            (
                "long option key",
                altered(option, &format!("{} = '1'", "k".repeat(129))),
                E::InvalidOption("k".repeat(64)),
            ),
            (
                "long option value",
                altered("270", &"é".repeat(257)),
                E::InvalidOption("handy_rot".into()),
            ),
            (
                "control",
                altered("270", r"2\n70"),
                E::InvalidOption("handy_rot".into()),
            ),
            (
                "bidi",
                altered("270", "2\u{202e}70"),
                E::InvalidOption("handy_rot".into()),
            ),
            (
                "too many options",
                altered(option, &many(512, |i| format!("o{i}"))),
                E::TooManyEntries("options.handy".into()),
            ),
        ];
        let wrong: Vec<String> = cases
            .into_iter()
            .filter_map(|(name, text, expected)| {
                let got = parse(text.as_bytes()).map(|_| "accepted");
                (got != Err(expected.clone())).then(|| format!("{name}: {got:?}, not {expected:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_file_at_every_limit_is_accepted() {
        let options = many(510, |i| format!("o{i}"));
        let long = format!("{} = '{}'\n", "k".repeat(128), "é".repeat(256));
        let text = altered("handy_new = \"on\"\n", &format!("{options}{long}"));
        let text = text.replace("port = 0", "port = 1");
        let padding = 262_144 - text.len() - 1;
        let text = format!("{text}#{}", "x".repeat(padding));
        let file = parse(text.as_bytes()).unwrap();
        assert_eq!(file.cores["handy"].options.len(), 512);
        let one_more = format!("{text}x");
        assert_eq!(parse(one_more.as_bytes()), Err(TransferError::TooLarge));
    }

    #[test]
    fn an_unknown_key_is_refused_in_every_table() {
        let places = [
            ("[definition]\n", "path = '/x'\n[definition]\n"),
            (
                "[definition.system]\n",
                "path = '/x'\n[definition.system]\n",
            ),
            ("[definition.cores]\n", "path = '/x'\n[definition.cores]\n"),
            (
                "[definition.origin]\n",
                "path = '/x'\n[definition.origin]\n",
            ),
            ("[[keyboard.handy]]\n", "path = '/x'\n[[keyboard.handy]]\n"),
            ("[gamepad.handy]\n", "path = '/x'\n[gamepad.handy]\n"),
            (
                "[gamepad.handy]\n",
                "[credentials]\nuser = 'x'\n[gamepad.handy]\n",
            ),
        ];
        for (from, to) in places {
            let got = parse(altered(from, to).as_bytes());
            assert!(
                matches!(
                    got,
                    Err(TransferError::Syntax(_)
                        | TransferError::Definition(DefinitionError::Syntax(_)))
                ),
                "{to}: {got:?}"
            );
        }
    }

    #[test]
    fn a_damaged_file_is_refused_without_a_panic() {
        for end in 0..FILE.len() {
            let _ = parse(&FILE.as_bytes()[..end]);
        }
        let deep = "a.".repeat(100_000);
        for text in [
            String::new(),
            format!("[{deep}a]"),
            format!("{deep}a = 1"),
            format!("a = {}", "[".repeat(200_000)),
            altered("\"b\"", &"{a=".repeat(50_000)),
            altered("\"b\"", "3"),
            altered("port = 0", "port = 0.5"),
            altered("[options.handy]", "[options]\nhandy = 'x'\n[options.x]"),
        ] {
            assert!(parse(text.as_bytes()).is_err(), "{:.60}", text);
        }
        assert!(parse(b"kind = \"\xff\"").is_err());
    }

    #[test]
    fn a_refusal_shows_no_character_that_could_mislead() {
        let bad = "x\u{202e}\u{2067}\u{180e}\u{206a}\u{2028}\u{1b}[31m\r\n\u{85}y";
        let escaped: String = bad
            .chars()
            .map(|c| format!("\\U{:08X}", u32::from(c)))
            .collect();
        let long = escaped.repeat(400);
        for bad in [escaped, long] {
            for text in [
                altered("KeyX", &bad),
                altered("button = \"a\"", &format!("button = \"{bad}\"")),
                altered("south", &format!("\"{bad}\"")),
                altered("south = \"b\"", &format!("south = \"{bad}\"")),
                altered("handy_rot", &format!("\"{bad}\"")),
                altered("[options.handy]", &format!("[options.\"{bad}\"]")),
                altered("[definition]", &format!("\"{bad}\" = 1\n[definition]")),
                altered("port = 0", &format!("port = 0\n\"{bad}\" = 1")),
                altered("software", &bad),
                altered("no-intro", &bad),
                altered("\"lnx\"", &format!("\"{bad}\"")),
                altered(
                    "[definition.cores]",
                    &format!("\"{bad}\" = 1\n[definition.cores]"),
                ),
            ] {
                let message = parse(text.as_bytes()).unwrap_err().to_string();
                let misleading = |c: char| {
                    c.is_control() || "\u{202e}\u{2067}\u{180e}\u{206a}\u{2028}".contains(c)
                };
                assert!(!message.contains(misleading), "{message:?}");
                assert!(message.chars().count() <= 240, "{message}");
            }
        }
    }

    #[test]
    fn an_export_lets_out_no_path_no_credential_and_no_other_setting() {
        let secret = emu_assets::Secret::new;
        let mut config = my_config();
        config.credentials.screenscraper = Some(crate::config_library::ScreenScraperConfig {
            dev_id: "leak-dev".into(),
            dev_password: secret("leak-devpass"),
            user: "leak-user".into(),
            password: secret("leak-pass"),
        });
        config.library.roots = vec!["leak-roms".into()];
        config.set_keymap("default", KeyMap::genesis_default());
        config.set_keymap("handy", KeyMap::genesis_default());
        config.set_keymap("handy@other", KeyMap::genesis_default());
        config.input.pad_device = table(&[("handy", "leak-device")]);
        config.input.gamepad.devices.insert(
            "leak-guid".into(),
            crate::config_gamepad::GamepadDeviceConfig {
                name: Some("leak-pad".into()),
                map: table(&[("south", "b2")]),
                ..Default::default()
            },
        );
        config.custom_systems.works_for_me = ["handy@lynx".to_owned()].into();
        config.custom_systems.content_accepted = ["handy".to_owned()].into();
        config.extra.insert("leak".into(), "leak-extra".into());
        config
            .core_options
            .insert("other_core".into(), table(&[("leak", "leak")]));
        let options = config.core_options.get_mut("handy").unwrap();
        let paths = [
            "/home/leak",
            " /home/leak",
            "\"/home/leak\"",
            "~/leak",
            r"C:\leak",
            "d:/leak",
            r"\\server\leak",
            "file:///leak",
            "dir=/leak",
            "a;/leak",
            "{/leak}",
            "</leak>",
            "a>/leak",
            "../leak",
            r"..\leak",
            "dir=../leak",
            "~leak/x",
            "dir=~leak/x",
            "$HOME/leak",
            r"$env:HOME\leak",
            "${HOME}/leak",
            r"%APPDATA%\leak",
        ];
        for (i, path) in paths.into_iter().enumerate() {
            options.insert(format!("path{i:02}"), path.to_owned());
        }
        let got = export(&catalog(), &config, "lynx").unwrap();
        assert_eq!(
            got.text,
            export(&catalog(), &my_config(), "lynx").unwrap().text
        );
        let names: Vec<LeftOut> = (0..22)
            .map(|i| left(LeftOutKind::Option, "handy", &format!("path{i:02}")))
            .collect();
        assert_eq!(got.left_out, names);
    }

    #[test]
    fn an_option_that_only_looks_a_little_like_a_path_is_exported() {
        let kept = table(&[
            ("a", "50Hz/60Hz"),
            ("b", "16:9"),
            ("c", "50% / 60%"),
            ("d", ""),
            ("e", "Player 1/2"),
            ("f", "~10%"),
            ("g", "50%/60%"),
            ("h", "~10%/20%"),
            ("i", "$5/10"),
            ("j", "a/b/c"),
        ]);
        let mut config = Config::default();
        config.core_options.insert("handy".into(), kept.clone());
        let text = export(&catalog(), &config, "lynx").unwrap().text;
        assert_eq!(parse(text.as_bytes()).unwrap().cores["handy"].options, kept);
    }

    #[test]
    fn a_config_edited_by_hand_still_gives_a_file_that_can_be_read() {
        let mut config = Config::default();
        config.set_keymap("handy@lynx", KeyMap::default());
        config.set_keymap(
            "mednafen_lynx@lynx",
            KeyMap::new(vec![(KeyCode::KeyX, 0, JoypadButton::A)]),
        );
        config.input.gamepad.bindings.insert(
            "handy@lynx".into(),
            table(&[
                (" South ", "B"),
                ("east", "NONE"),
                ("bogus", "b"),
                ("west", "bogus"),
            ]),
        );
        config.core_options.insert(
            "handy".into(),
            table(&[
                ("bad key", "1"),
                ("bidi", "a\u{202e}b"),
                ("good", "1"),
                ("mis\u{202e}lead\ning", "1"),
            ]),
        );
        let Exported { text, left_out } = export(&catalog(), &config, "lynx").unwrap();
        let wanted = [
            left(LeftOutKind::Button, "handy", "bogus"),
            left(LeftOutKind::Button, "handy", "west"),
            left(LeftOutKind::Option, "handy", "bad key"),
            left(LeftOutKind::Option, "handy", "bidi"),
            left(LeftOutKind::Option, "handy", "misleading"),
        ];
        assert_eq!(left_out, wanted);
        let cores = parse(text.as_bytes()).unwrap().cores;
        assert_eq!(cores["handy"].keys, Some(KeyMap::default()));
        assert_eq!(
            cores["handy"].pad,
            table(&[("south", "b"), ("east", "none")])
        );
        assert_eq!(cores["handy"].options, table(&[("good", "1")]));
        assert_eq!(
            cores["mednafen_lynx"].keys,
            Some(KeyMap::new(vec![(KeyCode::KeyX, 0, JoypadButton::A)]))
        );
    }

    #[test]
    fn what_no_import_would_take_is_not_exported() {
        let mut config = Config::default();
        let options = (0..513).map(|i| (format!("o{i}"), "1".to_owned()));
        config
            .core_options
            .insert("handy".into(), options.collect());
        assert_eq!(
            export(&catalog(), &config, "lynx"),
            Err(TransferError::TooManyEntries("options.handy".into()))
        );
        for id in ["megadrive", "nothing"] {
            let got = export(&catalog(), &my_config(), id);
            assert_eq!(got, Err(TransferError::UnknownMachine), "{id}");
        }
    }

    #[test]
    fn the_settings_go_where_the_game_looks_for_them() {
        let catalog = catalog();
        let system = catalog.system("lynx").unwrap();
        let style = crate::keyboard::PadStyle::Generic;
        let key = crate::keyboard::profile_key_for(system, style, "handy");
        assert_eq!(key, "handy@lynx");
        let file = parse(FILE.as_bytes()).unwrap();
        let config = merged(&Config::default(), &file, &BTreeSet::new(), Keep::File);
        assert!(config.input.keyboard.contains_key(&key));
        assert!(config.input.gamepad.bindings.contains_key(&key));
    }
    /// About 12 KiB of tables inside tables, more than the stack of a thread can take.
    fn deep_toml() -> String {
        let key = vec!["a"; 79].join(".");
        format!(
            "{key} = {}1{}",
            format!("{{ {key} = ").repeat(78),
            " }".repeat(78)
        )
    }

    #[test]
    fn a_small_file_cannot_overflow_the_stack() {
        for text in [
            altered("[definition]", &format!("{}\n[definition]", deep_toml())),
            altered(
                "[definition.system]",
                &format!("{}\n[definition.system]", deep_toml()),
            ),
            FILE.to_owned() + &deep_toml(),
        ] {
            let got = std::thread::Builder::new()
                .stack_size(1 << 20)
                .spawn(move || parse(text.as_bytes()))
                .unwrap()
                .join()
                .unwrap();
            assert_eq!(got, Err(TransferError::Syntax("nested too deeply".into())));
        }
    }

    #[test]
    fn the_options_of_a_shared_core_are_taken_only_when_the_user_says_so() {
        let file = parse(FILE.as_bytes()).unwrap();
        let shared = BTreeSet::from(["handy".to_owned()]);
        let before = Config::default();
        let mine = merged(&before, &file, &shared, Keep::Mine);
        assert!(mine.core_options.is_empty(), "{:?}", mine.core_options);
        assert!(mine.input.keyboard.contains_key("handy@lynx"));
        assert!(mine.input.gamepad.bindings.contains_key("handy@lynx"));
        let taken = merged(&before, &file, &shared, Keep::File);
        assert_eq!(
            taken.core_options["handy"],
            table(&[("handy_new", "on"), ("handy_rot", "270")])
        );
        // The same options here already: both answers give the same, nothing to ask.
        assert_eq!(merged(&taken, &file, &shared, Keep::Mine), taken);
    }

    #[test]
    fn a_key_kept_for_the_shortcuts_is_refused_and_never_exported() {
        for name in [
            "ControlLeft",
            "ControlRight",
            "AltLeft",
            "AltRight",
            "SuperLeft",
            "SuperRight",
        ] {
            assert_eq!(
                parse(altered("KeyX", name).as_bytes()),
                Err(TransferError::ModifierKey(name.into()))
            );
        }
        let mut config = Config::default();
        let ctrl = (KeyCode::ControlLeft, 0, JoypadButton::B);
        let x = (KeyCode::KeyX, 0, JoypadButton::A);
        config.set_keymap("handy@lynx", KeyMap::new(vec![ctrl, x]));
        // Nothing left of this one: an empty table would unbind every key of the other computer.
        config.set_keymap("mednafen_lynx@lynx", KeyMap::new(vec![ctrl]));
        let got = export(&catalog(), &config, "lynx").unwrap();
        let wanted = ["handy", "mednafen_lynx"].map(|c| left(LeftOutKind::Key, c, "ControlLeft"));
        assert_eq!(got.left_out, wanted);
        let cores = parse(got.text.as_bytes()).unwrap().cores;
        assert_eq!(cores.len(), 1);
        assert_eq!(cores["handy"].keys, Some(KeyMap::new(vec![x])));
    }
}
