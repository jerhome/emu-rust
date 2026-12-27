//! Core choice for a game. Pure: no file system, no network (callers pass what is installed).
//! System keys are **libretro database names** (`"Nintendo - Game Boy"`), the same as `.info` `database`
//! fields, libretro-thumbnails and the `.rdb` files, shared with emu-library.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::LocalizedText;

use super::info::is_safe_relative_path;
use super::{CoreId, CoreInfo, Platform};

const BUILTIN: &str = include_str!("../../data/cores.toml");

/// What is known of a core that is not examined, for the machines the user adds. Apart from `[cores.*]`, which would
/// make [`CorePreferences::is_examined`] true.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddedCoreFacts {
    /// The machine of the core is a computer (`true`) or not; `None`: not known.
    #[serde(default)]
    pub computer: Option<bool>,
}

/// What emu-rust knows of one machine played by a core that the user adds: `[[added_machines]]` of `cores.toml`
/// (design v8.6, keyboard and mouse, §3.1). One entry per (core, machine); it never makes the core examined.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AddedMachine {
    pub core: String,
    /// libretro database name of the machine; `None`: the arcade machine.
    pub database: Option<String>,
    /// The entries of the core with this flag replace the databases of its `.info`.
    pub offered: bool,
    pub pretested: Option<Pretested>,
    /// Below every setting of the user.
    pub options: BTreeMap<String, String>,
    /// Same, only when the core plays a working copy.
    pub copy_options: BTreeMap<String, String>,
    /// Option keys shown first in the options of the game.
    pub featured_options: Vec<String>,
    pub ports: Vec<PortDevice>,
    /// How a game starts; `None`: the keyboard.
    pub input: Option<AddedInput>,
    /// Virtual keyboard (`emu-ui/data/keyboards/<id>.toml`); `None`: the PC one.
    pub keyboard: Option<String>,
    /// A machine with CDs that needs the keyboard and the mouse.
    pub session: bool,
    /// Starts without a game from the « Ordinateurs » menu.
    pub no_game: bool,
    /// The core needs the libretro VFS.
    pub vfs: bool,
    /// Paths below `system/` without which the core crashes; the launch is refused while one is missing.
    pub required_files: Vec<String>,
}

/// Who tried the machine with its core before the release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pretested {
    Manual,
    Automatic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AddedInput {
    Keyboard,
    Joystick,
}

/// `port` starts at 0, as in libretro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortDevice {
    pub port: u32,
    pub device: u32,
}

/// Highest `port` of an entry.
const MAX_PORT: u32 = 7;

impl AddedMachine {
    fn check(&self) -> Result<(), String> {
        let core = &self.core;
        if CoreId::new(core).is_none() {
            return Err(format!("invalid id: {core}"));
        }
        let mut keys = self
            .options
            .keys()
            .chain(self.copy_options.keys())
            .chain(&self.featured_options);
        if let Some(key) = keys.find(|k| !is_option_key(k)) {
            return Err(format!("invalid option for {core}: {key}"));
        }
        if let Some(p) = self.ports.iter().find(|p| p.port > MAX_PORT) {
            return Err(format!("invalid port for {core}: {}", p.port));
        }
        if let Some(path) = self
            .required_files
            .iter()
            .find(|p| !is_safe_relative_path(p))
        {
            return Err(format!("unsafe path for {core}: {path}"));
        }
        if self.offered && self.database.is_none() {
            return Err(format!("offered machine of {core} without a database"));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreferencesFile {
    systems: BTreeMap<String, SystemEntry>,
    #[serde(default)]
    cores: BTreeMap<String, CoreEntry>,
    #[serde(default)]
    added_cores: BTreeMap<String, AddedCoreFacts>,
    #[serde(default)]
    added_machines: Vec<AddedMachine>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SystemEntry {
    cores: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CoreEntry {
    #[serde(default)]
    media: Option<CoreMediaPolicy>,
    #[serde(default)]
    media_direct: Vec<String>,
    #[serde(default)]
    game_saves: Vec<String>,
    #[serde(default)]
    builtin_firmware: Option<BuiltinFirmware>,
    #[serde(default)]
    required_firmware: BTreeMap<String, RequiredFirmwareEntry>,
    #[serde(default)]
    recommended_on: Vec<String>,
    #[serde(default)]
    options: BTreeMap<String, String>,
    // 4.0 keys (design v4.0 §3.3).
    #[serde(default)]
    folders: Option<FolderPolicy>,
    #[serde(default)]
    vfs: bool,
    #[serde(default)]
    analog: bool,
    #[serde(default)]
    system_caches: Vec<String>,
    #[serde(default)]
    featured_options: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    layout_option: Option<LayoutOptionEntry>,
    // 5.0 keys (design v5.0 §3.3).
    #[serde(default)]
    save_scope: SaveScopePref,
    #[serde(default)]
    fastforward_override: bool,
    #[serde(default)]
    variable_state_size: bool,
    #[serde(default)]
    options_by_extension: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    m3u_launch: Option<M3uLaunchPref>,
    #[serde(default)]
    multi_disc: MultiDiscPref,
    #[serde(default)]
    actions: Option<ActionsEntry>,
    // 7.0 keys (design v7.0 §3.3).
    #[serde(default)]
    pad_devices: Option<PadDevicesEntry>,
    #[serde(default)]
    save_family: Option<String>,
    // 7.1 key (ADR 0023 §5).
    #[serde(default)]
    optional_firmware: BTreeMap<String, Vec<OptionalFirmware>>,
}

#[derive(Deserialize)]
struct PadDevicesEntry {
    default: String,
    #[serde(flatten)]
    modes: BTreeMap<String, u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionsEntry {
    #[serde(default)]
    tape_play: Option<String>,
    #[serde(default)]
    tape_stop: Option<String>,
    #[serde(default)]
    tape_rewind: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutOptionEntry {
    option: String,
    fallback: String,
    #[serde(default)]
    map: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequiredFirmwareEntry {
    variant: FirmwareVariant,
    default: String,
    #[serde(default)]
    fallback: Option<FirmwareFallback>,
    files: BTreeMap<String, String>,
}

/// How content files reach a core (ADR 0015 §5), `media` in `data/cores.toml`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoreMediaPolicy {
    /// Paths handed over as they are (the core never writes into them).
    #[default]
    Direct,
    /// The core writes into disk images: it gets a working copy, the user's files are never modified.
    WorkingCopy,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct CoreProps {
    media: CoreMediaPolicy,
    media_direct: Vec<String>,
    game_saves: Vec<String>,
    builtin_firmware: Option<BuiltinFirmware>,
    required_firmware: BTreeMap<String, RequiredFirmware>,
    recommended_on: Vec<Platform>,
    options: Vec<(String, String)>,
    folders: Option<FolderPolicy>,
    vfs: bool,
    analog: bool,
    system_caches: Vec<String>,
    featured_options: BTreeMap<String, Vec<String>>,
    layout_option: Option<LayoutOption>,
    save_scope: SaveScopePref,
    fastforward_override: bool,
    variable_state_size: bool,
    options_by_extension: BTreeMap<String, Vec<(String, String)>>,
    m3u_launch: Option<M3uLaunchPref>,
    multi_disc: MultiDiscPref,
    actions: CoreActions,
    pad_devices: Option<PadDevices>,
    save_family: Option<String>,
    optional_firmware: BTreeMap<String, Vec<OptionalFirmware>>,
}

/// Identifier of each pad mode of a core (`RETRO_DEVICE_*` as declared through `SET_CONTROLLER_INFO`), from
/// `pad_devices` of `data/cores.toml` (design v7.0 §3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PadDevices {
    /// Mode key (`"digital"`, `"dualshock"`) → device id (≤ 0xFFFF).
    pub modes: BTreeMap<String, u32>,
    /// Key of `modes` used when neither the game nor the config chooses.
    pub default: String,
}

/// Ordered core preferences per system, from the embedded `data/cores.toml`, plus user overrides
/// (`[cores.preferred]` in `config.toml`, keyed by database name), which go first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CorePreferences {
    systems: BTreeMap<String, Vec<CoreId>>,
    cores: BTreeMap<CoreId, CoreProps>,
    /// Cores named by the embedded `cores.toml` itself (not by overrides or custom systems).
    examined: BTreeSet<CoreId>,
    /// System keys of the embedded `cores.toml` (set by `parse` only: `with_overrides` adds keys to `systems`).
    official_keys: BTreeSet<String>,
    /// `[added_cores.*]`: never in `examined`.
    added: BTreeMap<CoreId, AddedCoreFacts>,
    /// `[[added_machines]]`, in file order: never in `examined`.
    machines: Vec<AddedMachine>,
    /// Core the user chose per system key (`with_overrides`): survives `with_custom_systems`.
    user_choice: BTreeMap<String, CoreId>,
}

impl CorePreferences {
    /// Custom systems `(core key, cores)`. A key also in `cores.toml` is replaced only when listed in `masked`
    /// (official system hidden by an active definition, ADR 0025 §10); otherwise left untouched. A masked
    /// official key given an empty list keeps the official list (a definition always has a core; an empty one
    /// must not leave the system without any). The user's own choice (`with_overrides`) stays first, whatever
    /// the call order.
    pub fn with_custom_systems(
        mut self,
        systems: &[(String, Vec<CoreId>)],
        masked: &[String],
    ) -> Self {
        for (key, cores) in systems {
            let official = self.official_keys.contains(key);
            if official && (!masked.contains(key) || cores.is_empty()) {
                continue;
            }
            let mut unique: Vec<CoreId> = Vec::new();
            for core in cores {
                if !unique.contains(core) {
                    unique.push(core.clone());
                }
            }
            if let Some(choice) = self.user_choice.get(key) {
                unique.retain(|c| c != choice);
                unique.insert(0, choice.clone());
            }
            self.systems.insert(key.clone(), unique);
        }
        self
    }

    /// `[added_cores.*]` of `data/cores.toml` (design v8.6 §4); `None`: nothing is known of `core`.
    pub fn added_core(&self, core: &CoreId) -> Option<&AddedCoreFacts> {
        self.added.get(core)
    }

    /// The entry of the machine of `database` (`None`: the arcade machine) when `core` plays it.
    pub fn added_machine(&self, core: &CoreId, database: Option<&str>) -> Option<&AddedMachine> {
        self.machines_of(core)
            .find(|m| m.database.as_deref() == database)
    }

    /// The machines that replace the databases of the `.info` of `core`, in file order; empty: the `.info` stands.
    pub fn offered_machines(&self, core: &CoreId) -> Vec<&str> {
        self.machines_of(core)
            .filter(|m| m.offered)
            .filter_map(|m| m.database.as_deref())
            .collect()
    }

    /// The required files of every machine of `core`, each once.
    pub fn required_files(&self, core: &CoreId) -> Vec<&str> {
        let mut files: Vec<&str> = Vec::new();
        for file in self.machines_of(core).flat_map(|m| &m.required_files) {
            if !files.contains(&file.as_str()) {
                files.push(file);
            }
        }
        files
    }

    fn machines_of(&self, core: &CoreId) -> impl Iterator<Item = &AddedMachine> {
        self.machines.iter().filter(|m| m.core == core.as_str())
    }

    /// These entries instead of those of `cores.toml`, unchecked: for the tests of the other crates.
    #[doc(hidden)]
    pub fn with_added_machines(mut self, machines: Vec<AddedMachine>) -> Self {
        self.machines = machines;
        self
    }

    /// Whether `core` is listed in `cores.toml` (examined: no « unverified content » warning).
    pub fn is_examined(&self, core: &CoreId) -> bool {
        self.examined.contains(core)
    }

    /// Parses the embedded `data/cores.toml`; a parse error is a bug caught by a unit test.
    pub fn builtin() -> Self {
        match Self::parse(BUILTIN) {
            Ok(prefs) => prefs,
            Err(e) => {
                tracing::error!("data/cores.toml is invalid: {e}");
                Self::default()
            }
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
        let file: PreferencesFile = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut systems = BTreeMap::new();
        for (system, entry) in file.systems {
            let mut cores = Vec::new();
            for core in entry.cores {
                let id = CoreId::new(&core).ok_or_else(|| format!("invalid id: {core}"))?;
                if !cores.contains(&id) {
                    cores.push(id);
                }
            }
            systems.insert(system, cores);
        }
        let mut cores = BTreeMap::new();
        for (core, entry) in file.cores {
            let id = CoreId::new(&core).ok_or_else(|| format!("invalid id: {core}"))?;
            if let Some(key) = entry.options.keys().find(|k| !is_option_key(k)) {
                return Err(format!("invalid option for {core}: {key}"));
            }
            let props = core_props(&core, entry)?;
            cores.insert(id, props);
        }
        let mut added = BTreeMap::new();
        for (core, facts) in file.added_cores {
            let id = CoreId::new(&core).ok_or_else(|| format!("invalid id: {core}"))?;
            added.insert(id, facts);
        }
        let mut pairs = BTreeSet::new();
        for machine in &file.added_machines {
            machine.check()?;
            if !pairs.insert((&machine.core, &machine.database)) {
                return Err(format!("two entries for a machine of {}", machine.core));
            }
        }
        let official_keys = systems.keys().cloned().collect();
        let examined = systems
            .values()
            .flatten()
            .chain(cores.keys())
            .cloned()
            .collect();
        Ok(Self {
            systems,
            cores,
            examined,
            official_keys,
            added,
            machines: file.added_machines,
            user_choice: BTreeMap::new(),
        })
    }

    /// Parses a `data/cores.toml`-format text (tests of sibling modules); panics on invalid data.
    #[cfg(test)]
    pub(crate) fn builtin_from_text_for_tests(text: &str) -> Self {
        Self::parse(text).unwrap()
    }

    /// `system → core_id` from the user config; invalid ids are ignored with a warning.
    pub fn with_overrides(mut self, overrides: &BTreeMap<String, String>) -> Self {
        for (system, core) in overrides {
            let Some(id) = CoreId::new(core.trim()) else {
                tracing::warn!("[cores.preferred] {system}: invalid core identifier, ignored");
                continue;
            };
            let cores = self.systems.entry(system.clone()).or_default();
            cores.retain(|c| c != &id);
            cores.insert(0, id.clone());
            self.user_choice.insert(system.clone(), id);
        }
        self
    }

    /// Preferred cores for a system, best first (empty if unknown).
    pub fn for_system(&self, system: &str) -> &[CoreId] {
        self.systems.get(system).map_or(&[], Vec::as_slice)
    }

    /// `media` of `data/cores.toml`; `Direct` for cores without an entry.
    pub fn media_policy(&self, core: &CoreId) -> CoreMediaPolicy {
        self.cores
            .get(core)
            .map_or_else(CoreMediaPolicy::default, |p| p.media)
    }

    /// Frontend defaults for the core's options (`options` of `data/cores.toml`), sorted by key. They sit
    /// above the core's own defaults and below every user setting (ADR 0015 §8).
    pub fn frontend_options(&self, core: &CoreId) -> Vec<(String, String)> {
        self.cores
            .get(core)
            .map_or_else(Vec::new, |p| p.options.clone())
    }

    /// `media_direct` of `data/cores.toml`: lower-case extensions never copied nor extracted for this core
    /// (puae: `ipf`, `lha`; design v3.0 §3.5.1). Empty for cores without the key. Same name everywhere:
    /// `cores.toml` key, this accessor, `emu_runtime::MediaRules::media_direct`.
    pub fn media_direct(&self, core: &CoreId) -> Vec<String> {
        self.cores
            .get(core)
            .map_or_else(Vec::new, |p| p.media_direct.clone())
    }

    /// `game_saves` of `data/cores.toml`: file-name patterns of the save files the core writes in its saves
    /// directory (`{game}.save*.adf`), for `emu_runtime::reset_core_game_files` (design v3.0 §3.5.3).
    /// Patterns holding a separator, `..` or more than one `*` are refused when the file is parsed.
    pub fn game_save_patterns(&self, core: &CoreId) -> Vec<String> {
        self.cores
            .get(core)
            .map_or_else(Vec::new, |p| p.game_saves.clone())
    }

    /// `[cores.<core>.required_firmware."<system>"]` of `data/cores.toml` (`system` = libretro database name),
    /// input of [`super::check_required`]. `None`: no table (use `builtin_firmware`, else the 1.0 `.info` check).
    pub fn required_firmware(&self, core: &CoreId, system: &str) -> Option<&RequiredFirmware> {
        self.cores.get(core)?.required_firmware.get(system)
    }

    /// `[cores.<core>.optional_firmware]."<system>"` of `data/cores.toml` (7.1, ADR 0023 §5): original files the
    /// user may provide to improve the core. Never downloaded; inert when the installed `.info` does not list the
    /// file (see [`super::firmware_enhancements`]). Empty when absent.
    pub fn optional_firmware(&self, core: &CoreId, system: &str) -> &[OptionalFirmware] {
        self.cores
            .get(core)
            .and_then(|p| p.optional_firmware.get(system))
            .map_or(&[], Vec::as_slice)
    }

    /// `builtin_firmware` of `data/cores.toml`: ROMs compiled into the core (AROS in puae; cap32, VICE in 5.0).
    pub fn builtin_firmware(&self, core: &CoreId) -> Option<BuiltinFirmware> {
        self.cores.get(core)?.builtin_firmware.clone()
    }

    /// `recommended_on` of `data/cores.toml` (`["macos"]` for puae2021; values `linux`, `windows`, `macos`):
    /// the core selector of the Cores screen then shows « recommandé sur Mac » next to this alternative, on
    /// every OS. Never changes the default order (user decision of 2026-11-21: puae stays first everywhere).
    pub fn recommended_on(&self, core: &CoreId) -> Vec<Platform> {
        self.cores
            .get(core)
            .map_or_else(Vec::new, |p| p.recommended_on.clone())
    }

    /// `folders` of `data/cores.toml` (design v4.0 §3.3): how an unpacked game folder reaches the core.
    /// `None`: folders are refused for this core.
    pub fn folder_policy(&self, core: &CoreId) -> Option<FolderPolicy> {
        self.cores.get(core)?.folders
    }

    /// `vfs = true` of `data/cores.toml`: the frontend answers `GET_VFS_INTERFACE` (`CoreConfig::provide_vfs`).
    /// `false` for cores without the key (puae, hatari: unchanged).
    pub fn provides_vfs(&self, core: &CoreId) -> bool {
        self.cores.get(core).is_some_and(|p| p.vfs)
    }

    /// `[cores.<core>.featured_options] "<system>" = […]`: option keys shown first (« Réglages DOS »), in file
    /// order. Unknown core or system ⇒ empty.
    pub fn featured_options(&self, core: &CoreId, system: &str) -> Vec<String> {
        self.cores
            .get(core)
            .and_then(|p| p.featured_options.get(system))
            .cloned()
            .unwrap_or_default()
    }

    /// `layout_option` of `data/cores.toml`: core option computed from the system language (design v3.0 §3.5.4,
    /// v4.0 §3.3). `None` for cores without the key.
    pub fn layout_option(&self, core: &CoreId) -> Option<LayoutOption> {
        self.cores.get(core)?.layout_option.clone()
    }

    /// `analog = true` of `data/cores.toml`: sticks are passed as `RETRO_DEVICE_ANALOG` and no longer converted
    /// to the D-pad (ADR 0016 amended). `false` without the key.
    pub fn analog(&self, core: &CoreId) -> bool {
        self.cores.get(core).is_some_and(|p| p.analog)
    }

    /// `system_caches` of `data/cores.toml`: plain file names the core writes at the root of `system/` and that
    /// go stale after an install / import there (`DOSBoxPureMidiCache.txt`), for
    /// [`crate::bios::invalidate_system_caches`]. Empty without the key.
    pub fn system_caches(&self, core: &CoreId) -> Vec<String> {
        self.cores
            .get(core)
            .map_or_else(Vec::new, |p| p.system_caches.clone())
    }

    /// `save_scope` of `data/cores.toml` (design v5.0 §3.3): `Game` ⇒ `emu_runtime::SaveScope::Game` (cap32).
    /// `Core` for cores without the key.
    pub fn save_scope(&self, core: &CoreId) -> SaveScopePref {
        self.cores
            .get(core)
            .map_or_else(SaveScopePref::default, |p| p.save_scope)
    }

    /// `fastforward_override = true` of `data/cores.toml`: the core may request fast-forward (env 64,
    /// `CoreConfig::fastforward_override`). `false` without the key.
    pub fn fastforward_override(&self, core: &CoreId) -> bool {
        self.cores.get(core).is_some_and(|p| p.fastforward_override)
    }

    /// `variable_state_size = true` of `data/cores.toml` (VICE): `CoreConfig::variable_state_size`. `false`
    /// without the key.
    pub fn variable_state_size(&self, core: &CoreId) -> bool {
        self.cores.get(core).is_some_and(|p| p.variable_state_size)
    }

    /// `[cores.<core>.options_by_extension] <ext> = { key = "value" }` (cap32: `cpr` ⇒ `cap32_model = "6128+"`):
    /// third source of the computed defaults (design v3.0 §3.5.4). `extension`: case ignored, without the dot.
    /// Sorted by key; empty for an unknown core or extension.
    pub fn options_by_extension(&self, core: &CoreId, extension: &str) -> Vec<(String, String)> {
        self.cores
            .get(core)
            .and_then(|p| p.options_by_extension.get(&extension.to_ascii_lowercase()))
            .cloned()
            .unwrap_or_default()
    }

    /// `m3u_launch` of `data/cores.toml` (`"command"` cap32, `"program"` VICE) ⇒ `emu_runtime::M3uLaunch`.
    /// `None` without the key (`M3uLaunch::None`).
    pub fn m3u_launch(&self, core: &CoreId) -> Option<M3uLaunchPref> {
        self.cores.get(core)?.m3u_launch
    }

    /// `multi_disc` of `data/cores.toml`; `Playlist` without the key or for an unknown core.
    pub fn multi_disc(&self, core: &CoreId) -> MultiDiscPref {
        self.cores
            .get(core)
            .map(|p| p.multi_disc)
            .unwrap_or_default()
    }

    /// `pad_devices` of `data/cores.toml`: device id per pad mode; `None` for a core without the key.
    pub fn pad_devices(&self, core: &CoreId) -> Option<PadDevices> {
        self.cores.get(core)?.pad_devices.clone()
    }

    /// `save_family` of `data/cores.toml`: cores of one family have interchangeable `SAVE_RAM` files.
    pub fn save_family(&self, core: &CoreId) -> Option<String> {
        self.cores.get(core)?.save_family.clone()
    }

    /// Installed or not, every core declaring `save_family = family` (catalog order).
    pub fn save_family_cores(&self, family: &str) -> Vec<CoreId> {
        self.cores
            .iter()
            .filter(|(_, p)| p.save_family.as_deref() == Some(family))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// `[cores.<core>.actions]` of `data/cores.toml`: keys pressed by the « Cassette » menu. Names checked when
    /// the file is parsed against the libretro key names. All `None` without the table.
    pub fn actions(&self, core: &CoreId) -> CoreActions {
        self.cores
            .get(core)
            .map_or_else(CoreActions::default, |p| p.actions.clone())
    }

    /// Systems known to the preferences (for "install recommended cores").
    pub fn systems(&self) -> impl Iterator<Item = (&str, &[CoreId])> {
        self.systems.iter().map(|(s, c)| (s.as_str(), c.as_slice()))
    }
}

/// `save_scope` of `data/cores.toml` (design v5.0 §3.3; not `save_dir`, a path of `CoreConfig`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveScopePref {
    /// `<saves>/<core_id>/` (sub-folder only for a homonym, 2.1).
    #[default]
    Core,
    /// `<saves>/<core_id>/<save_name>/` for every game. Only such a core may list a `game_saves` pattern without
    /// `{game}` (`*.sav`): on a shared folder it would delete the files of other games.
    Game,
}

/// `m3u_launch` of `data/cores.toml` (design v5.0 §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum M3uLaunchPref {
    /// `#COMMAND:<launch>` first line (cap32).
    Command,
    /// `<image>:<launch>` first entry (VICE).
    Program,
}

/// `multi_disc` of `data/cores.toml` (7.0.1, design v6.0 §12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiDiscPref {
    /// Several images ⇒ generated `.m3u`.
    #[default]
    Playlist,
    /// Several images ⇒ first one loaded, the others added through the disk control interface.
    DiskControl,
}

/// `[cores.<core>.actions]` of `data/cores.toml`: libretro key names without the `RETROK_` prefix (`"HOME"`,
/// `"F13"`), converted by the UI with `RetroKey::from_name` (emu-assets does not depend on emu-libretro).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoreActions {
    pub tape_play: Option<String>,
    pub tape_stop: Option<String>,
    pub tape_rewind: Option<String>,
}

impl CoreActions {
    /// No action declared: the « Cassette » menu is hidden.
    pub fn is_empty(&self) -> bool {
        self.tape_play.is_none() && self.tape_stop.is_none() && self.tape_rewind.is_none()
    }
}

/// `folders` of `data/cores.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderPolicy {
    /// The core gets a stored-zip snapshot of the folder (`emu_runtime::snapshot_folder`); the folder is never
    /// written.
    Snapshot,
}

/// Core option whose default is computed from the system language (`layout_option` of `data/cores.toml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutOption {
    /// Option key (`dosbox_pure_keyboard_layout`).
    pub option: String,
    /// BCP 47 language (`fr`, `fr-BE`) → option value; exact language first, then without region.
    pub map: BTreeMap<String, String>,
    /// Value when no entry matches (`us`).
    pub fallback: String,
}

impl LayoutOption {
    /// Value for a system locale (`fr-BE`, `fr_FR.UTF-8`, `de-CH`): exact language (case-insensitive), then the
    /// language without its region, else `fallback`. `None` (locale unknown) ⇒ `fallback`.
    pub fn value_for(&self, locale: Option<&str>) -> &str {
        let tag = locale
            .unwrap_or("")
            .split(['.', '@'])
            .next()
            .unwrap_or("")
            .replace('_', "-");
        let primary = tag.split('-').next().unwrap_or("");
        let find = |wanted: &str| {
            (!wanted.is_empty())
                .then(|| {
                    self.map
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(wanted))
                        .map(|(_, v)| v.as_str())
                })
                .flatten()
        };
        find(&tag)
            .or_else(|| find(primary))
            .unwrap_or(&self.fallback)
    }
}

/// Where the UI takes the variant passed to [`super::check_required`] from (`variant` of a
/// `required_firmware` table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirmwareVariant {
    /// Resolved machine model (Amiga: option `puae_model` after `auto` resolution).
    Model,
    /// Region of the game / disc (Mega CD in 6.0, PlayStation in 7.0).
    Region,
}

/// Core option that switches to the ROM built into the core when the wanted file is absent
/// (`("puae_kickstart", "aros")`): applied by the UI as a computed default, never written (design v3.0 §3.5.4).
/// TOML: a table `{ option, value }` (unchanged since 3.0) or the string `"core"` (7.0).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "FirmwareFallbackRepr")]
pub enum FirmwareFallback {
    /// Core option set to a value that selects the built-in ROM.
    Option { option: String, value: String },
    /// `fallback = "core"`: the core falls back by itself (PlayStation cores: HLE / OpenBIOS), nothing to set.
    Core,
}

impl FirmwareFallback {
    /// `(option, value)` to apply as a computed default; `None` for [`FirmwareFallback::Core`].
    pub fn option_value(&self) -> Option<(&str, &str)> {
        match self {
            Self::Option { option, value } => Some((option, value)),
            Self::Core => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum FirmwareFallbackRepr {
    Marker(FallbackMarker),
    Table(FallbackTable),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum FallbackMarker {
    Core,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FallbackTable {
    option: String,
    value: String,
}

impl From<FirmwareFallbackRepr> for FirmwareFallback {
    fn from(repr: FirmwareFallbackRepr) -> Self {
        match repr {
            FirmwareFallbackRepr::Marker(FallbackMarker::Core) => Self::Core,
            FirmwareFallbackRepr::Table(t) => Self::Option {
                option: t.option,
                value: t.value,
            },
        }
    }
}

/// One `[cores.<core>.required_firmware."<system>"]` table (design v3.0 §3.5.5). Data only: later versions
/// add tables, not code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredFirmware {
    /// libretro database name (`"Commodore - Amiga"`).
    pub system: String,
    pub variant: FirmwareVariant,
    /// Variant → file name relative to the system directory (`A500` → `kick34005.A500`).
    pub files: BTreeMap<String, String>,
    /// Key of `files` used when the variant is unknown.
    pub default: String,
    /// Requires `builtin_firmware` on the same core (checked when the file is parsed).
    pub fallback: Option<FirmwareFallback>,
}

/// One entry of `optional_firmware."<system>"` (7.1): `{ file, benefit, outside_info? }`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionalFirmware {
    /// Relative to the system directory (`is_safe_relative_path`, checked when the file is parsed).
    pub file: String,
    /// Shown as is (« musique Roland MT-32 »).
    pub benefit: LocalizedText,
    /// `true`: proposed even when the installed `.info` does not list the file (the core reads it from the
    /// system directory without declaring it, e.g. dosbox_pure and the Roland ROMs).
    #[serde(default)]
    pub outside_info: bool,
}

/// ROMs compiled into a core: nothing to provide, nothing downloaded. `notice` is the attribution shown in
/// the Cores screen and the release README (design v3.0 §3.5.7); never part of `THIRD-PARTY-DATA.txt`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuiltinFirmware {
    pub label: LocalizedText,
    pub notice: LocalizedText,
}

/// Checks and converts one `[cores.<core>]` table (the file is embedded, but its rules are those later
/// versions rely on: refused here rather than half-applied at run time).
fn core_props(core: &str, entry: CoreEntry) -> Result<CoreProps, String> {
    let mut media_direct = Vec::new();
    for ext in &entry.media_direct {
        let ext = ext.to_ascii_lowercase();
        if !is_extension(&ext) {
            return Err(format!("invalid media_direct for {core}: {ext}"));
        }
        if !media_direct.contains(&ext) {
            media_direct.push(ext);
        }
    }
    if let Some(pattern) = entry.game_saves.iter().find(|p| !is_save_pattern(p)) {
        return Err(format!("invalid game_saves for {core}: {pattern}"));
    }
    // Without `{game}` the pattern would hit other games' files in a shared folder.
    if entry.save_scope != SaveScopePref::Game
        && let Some(pattern) = entry.game_saves.iter().find(|p| !p.contains("{game}"))
    {
        return Err(format!(
            "game_saves without {{game}} for {core}: {pattern} (requires save_scope = \"game\")"
        ));
    }
    let mut required_firmware = BTreeMap::new();
    for (system, req) in entry.required_firmware {
        let req = RequiredFirmware {
            system: system.clone(),
            variant: req.variant,
            files: req.files,
            default: req.default,
            fallback: req.fallback,
        };
        check_required_table(core, &req, entry.builtin_firmware.is_some())?;
        required_firmware.insert(system, req);
    }
    let mut recommended_on = Vec::new();
    for os in &entry.recommended_on {
        let platform = match os.as_str() {
            "linux" => Platform::LinuxX86_64,
            "windows" => Platform::WindowsX86_64,
            "macos" => Platform::MacosX86_64,
            other => return Err(format!("invalid recommended_on for {core}: {other}")),
        };
        if !recommended_on.contains(&platform) {
            recommended_on.push(platform);
        }
    }
    let mut system_caches: Vec<String> = Vec::new();
    for name in &entry.system_caches {
        if !is_cache_name(name) {
            return Err(format!("invalid system_caches for {core}: {name}"));
        }
        if !system_caches.contains(name) {
            system_caches.push(name.clone());
        }
    }
    let mut featured_options = BTreeMap::new();
    for (system, keys) in entry.featured_options {
        let mut list: Vec<String> = Vec::new();
        for key in keys {
            if !is_option_key(&key) {
                return Err(format!(
                    "invalid featured_options for {core} ({system}): {key}"
                ));
            }
            if !list.contains(&key) {
                list.push(key);
            }
        }
        featured_options.insert(system, list);
    }
    let layout_option = entry
        .layout_option
        .map(|l| layout_option(core, l))
        .transpose()?;
    let mut options_by_extension = BTreeMap::new();
    for (ext, options) in entry.options_by_extension {
        if !is_extension(&ext) {
            return Err(format!("invalid options_by_extension for {core}: {ext}"));
        }
        if let Some((k, v)) = options
            .iter()
            .find(|(k, v)| !is_option_key(k) || !is_option_value(v))
        {
            return Err(format!(
                "invalid options_by_extension for {core} ({ext}): {k} = {v}"
            ));
        }
        options_by_extension.insert(ext, options.into_iter().collect());
    }
    let actions = match entry.actions {
        None => CoreActions::default(),
        Some(a) => CoreActions {
            tape_play: action_name(core, "tape_play", a.tape_play)?,
            tape_stop: action_name(core, "tape_stop", a.tape_stop)?,
            tape_rewind: action_name(core, "tape_rewind", a.tape_rewind)?,
        },
    };
    if entry.m3u_launch == Some(M3uLaunchPref::Program)
        && entry.media.unwrap_or_default() == CoreMediaPolicy::Direct
    {
        // `<image>:<program>` would carry a second `:` with an absolute Windows path (`C:\x.d64:prog`).
        return Err(format!(
            "m3u_launch = \"program\" requires media = \"working_copy\" for {core}"
        ));
    }
    if entry.multi_disc == MultiDiscPref::DiskControl
        && entry.media.unwrap_or_default() == CoreMediaPolicy::WorkingCopy
    {
        // The disk control path hands the images over in place, without working copies.
        return Err(format!(
            "multi_disc = \"disk_control\" is incompatible with media = \"working_copy\" for {core}"
        ));
    }
    let pad_devices = entry
        .pad_devices
        .map(|p| pad_devices(core, p))
        .transpose()?;
    if let Some(family) = &entry.save_family
        && !is_family_name(family)
    {
        return Err(format!("invalid save_family for {core}: {family}"));
    }
    if let Some(file) = entry
        .optional_firmware
        .values()
        .flatten()
        .find(|f| !is_safe_relative_path(&f.file))
    {
        return Err(format!(
            "invalid optional_firmware for {core}: {}",
            file.file
        ));
    }
    let optional_firmware = entry.optional_firmware;
    Ok(CoreProps {
        media: entry.media.unwrap_or_default(),
        media_direct,
        game_saves: entry.game_saves,
        builtin_firmware: entry.builtin_firmware,
        required_firmware,
        recommended_on,
        options: entry.options.into_iter().collect(),
        folders: entry.folders,
        vfs: entry.vfs,
        analog: entry.analog,
        system_caches,
        featured_options,
        layout_option,
        save_scope: entry.save_scope,
        fastforward_override: entry.fastforward_override,
        variable_state_size: entry.variable_state_size,
        options_by_extension,
        m3u_launch: entry.m3u_launch,
        multi_disc: entry.multi_disc,
        actions,
        pad_devices,
        save_family: entry.save_family,
        optional_firmware,
    })
}

/// Pad mode keys are the frontend's (`digital`, `dualshock`); ids must fit a libretro device id.
fn pad_devices(core: &str, entry: PadDevicesEntry) -> Result<PadDevices, String> {
    if entry.modes.is_empty() || !entry.modes.contains_key(&entry.default) {
        return Err(format!(
            "pad_devices.default missing from the modes for {core}"
        ));
    }
    if let Some((mode, id)) = entry
        .modes
        .iter()
        .find(|(m, id)| !matches!(m.as_str(), "digital" | "dualshock") || **id > 0xFFFF)
    {
        return Err(format!("invalid pad_devices for {core}: {mode} = {id}"));
    }
    Ok(PadDevices {
        modes: entry.modes,
        default: entry.default,
    })
}

fn is_family_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Validates a key name of `[cores.<core>.actions]` against [`RETROK_NAMES`]; stored upper-cased.
fn action_name(core: &str, action: &str, name: Option<String>) -> Result<Option<String>, String> {
    let Some(name) = name else { return Ok(None) };
    let lower = name.to_ascii_lowercase();
    if lower == "unknown" || !RETROK_NAMES.contains(&lower.as_str()) {
        return Err(format!("invalid actions.{action} for {core}: {name}"));
    }
    Ok(Some(name.to_ascii_uppercase()))
}

/// `enum retro_key` identifiers of libretro.h without `RETROK_`, lower-cased. Copied from
/// `emu_libretro::keyboard` (this crate does not depend on it); the UI converts with `RetroKey::from_name`.
const RETROK_NAMES: &[&str] = &[
    "unknown",
    "backspace",
    "tab",
    "clear",
    "return",
    "pause",
    "escape",
    "space",
    "exclaim",
    "quotedbl",
    "hash",
    "dollar",
    "ampersand",
    "quote",
    "leftparen",
    "rightparen",
    "asterisk",
    "plus",
    "comma",
    "minus",
    "period",
    "slash",
    "0",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "colon",
    "semicolon",
    "less",
    "equals",
    "greater",
    "question",
    "at",
    "leftbracket",
    "backslash",
    "rightbracket",
    "caret",
    "underscore",
    "backquote",
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    "leftbrace",
    "bar",
    "rightbrace",
    "tilde",
    "delete",
    "kp0",
    "kp1",
    "kp2",
    "kp3",
    "kp4",
    "kp5",
    "kp6",
    "kp7",
    "kp8",
    "kp9",
    "kp_period",
    "kp_divide",
    "kp_multiply",
    "kp_minus",
    "kp_plus",
    "kp_enter",
    "kp_equals",
    "up",
    "down",
    "right",
    "left",
    "insert",
    "home",
    "end",
    "pageup",
    "pagedown",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "f13",
    "f14",
    "f15",
    "numlock",
    "capslock",
    "scrollock",
    "rshift",
    "lshift",
    "rctrl",
    "lctrl",
    "ralt",
    "lalt",
    "rmeta",
    "lmeta",
    "lsuper",
    "rsuper",
    "mode",
    "compose",
    "help",
    "print",
    "sysreq",
    "break",
    "menu",
    "power",
    "euro",
    "undo",
    "oem_102",
    "browser_back",
    "browser_forward",
    "browser_refresh",
    "browser_stop",
    "browser_search",
    "browser_favorites",
    "browser_home",
    "volume_mute",
    "volume_down",
    "volume_up",
    "media_next",
    "media_prev",
    "media_stop",
    "media_play_pause",
    "launch_mail",
    "launch_media",
    "launch_app1",
    "launch_app2",
];

fn layout_option(core: &str, entry: LayoutOptionEntry) -> Result<LayoutOption, String> {
    let context = format!("layout_option of {core}");
    if !is_option_key(&entry.option) {
        return Err(format!("{context}: invalid option {}", entry.option));
    }
    if !is_option_value(&entry.fallback) {
        return Err(format!("{context}: invalid fallback"));
    }
    if let Some((lang, value)) = entry
        .map
        .iter()
        .find(|(lang, value)| !is_language_tag(lang) || !is_option_value(value))
    {
        return Err(format!("{context}: invalid entry {lang} = {value}"));
    }
    // Case-insensitive lookup (`value_for`): two keys differing only by case would be ambiguous.
    let mut seen = std::collections::BTreeSet::new();
    if let Some(dup) = entry
        .map
        .keys()
        .find(|k| !seen.insert(k.to_ascii_lowercase()))
    {
        return Err(format!("{context}: duplicate language {dup}"));
    }
    Ok(LayoutOption {
        option: entry.option,
        map: entry.map,
        fallback: entry.fallback,
    })
}

/// BCP 47 language tag as written in `layout_option` maps (`fr`, `fr-BE`, `de-CH`).
fn is_language_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 16
        && tag
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// A core option value: non-empty, printable, no surrounding space.
fn is_option_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

/// A plain file name at the root of `system/` (same rule as `crate::bios::invalidate_system_caches`).
fn is_cache_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn check_required_table(
    core: &str,
    req: &RequiredFirmware,
    has_builtin: bool,
) -> Result<(), String> {
    let context = format!("required_firmware of {core} ({})", req.system);
    if req.files.is_empty() {
        return Err(format!("{context}: empty files table"));
    }
    if !req.files.contains_key(&req.default) {
        return Err(format!("{context}: unknown default {}", req.default));
    }
    if let Some(path) = req.files.values().find(|p| !is_safe_relative_path(p)) {
        return Err(format!("{context}: path refused {path}"));
    }
    if let Some(fallback) = &req.fallback {
        if !has_builtin {
            return Err(format!("{context}: fallback without builtin_firmware"));
        }
        if let Some((option, value)) = fallback.option_value()
            && (!is_option_key(option) || value.trim().is_empty())
        {
            return Err(format!("{context}: invalid fallback"));
        }
    }
    Ok(())
}

/// Lower-case file extension without the dot (`ipf`).
fn is_extension(ext: &str) -> bool {
    !ext.is_empty()
        && ext.len() <= 16
        && ext
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// A file-name pattern (design v3.0 §3.5.3): no separator, no `..`, at most one `*`, `{game}` the only
/// placeholder; it must name something else than "every file" (`*` alone is refused).
fn is_save_pattern(pattern: &str) -> bool {
    // Design v7.0 §3.2: up to two literal sub-folders (`opera/per_game/{game}.*.srm`); the last component is
    // the file-name pattern, folders carry no wildcard nor placeholder.
    let mut parts: Vec<&str> = pattern.split('/').collect();
    let Some(file) = parts.pop() else {
        return false;
    };
    if parts.len() > 2 || !parts.iter().all(|d| is_literal_folder(d)) {
        return false;
    }
    // Same rule as the runtime (`SaveGlob::new`): below a sub-folder the pattern must name the game.
    if !parts.is_empty() && !file.contains("{game}") {
        return false;
    }
    let without_game = file.replace("{game}", "");
    !file.is_empty()
        && file != "*"
        && pattern.len() <= 128
        && !pattern.contains(['\\', ':', '\0'])
        && !pattern.contains("..")
        && file.matches('*').count() <= 1
        && !without_game.contains(['{', '}'])
        && !file.starts_with(' ')
        && !file.ends_with([' ', '.'])
}

/// Runtime grammar (`SaveGlob::new`): `[a-z0-9_]+`.
fn is_literal_folder(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// libretro option keys are plain identifiers (`hatari_vkbd`).
fn is_option_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreChoice {
    Installed(CoreId),
    /// Nothing suitable installed; this one is recommended (UI offers to install it).
    Install(CoreId),
    /// No known core for this system / extension.
    Unknown,
}

/// 1. `system` (database name) known to `prefs` ⇒ first preferred core that is installed,
///    else `Install(first preferred)`.
/// 2. Otherwise, the first installed core (by id) whose `.info` lists `extension`.
/// 3. Otherwise `Unknown`.
pub fn choose_core(
    system: Option<&str>,
    extension: Option<&str>,
    installed: &[CoreId],
    infos: &BTreeMap<CoreId, CoreInfo>,
    prefs: &CorePreferences,
) -> CoreChoice {
    if let Some(preferred) = system
        .map(|s| prefs.for_system(s))
        .filter(|p| !p.is_empty())
    {
        return preferred
            .iter()
            .find(|id| installed.contains(id))
            .map_or_else(
                || CoreChoice::Install(preferred[0].clone()),
                |id| CoreChoice::Installed(id.clone()),
            );
    }
    if let Some(ext) = extension
        .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty())
    {
        let mut sorted: Vec<&CoreId> = installed.iter().collect();
        sorted.sort();
        if let Some(id) = sorted
            .into_iter()
            .find(|id| infos.get(*id).is_some_and(|i| i.extensions.contains(&ext)))
        {
            return CoreChoice::Installed(id.clone());
        }
    }
    CoreChoice::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: &str = "Nintendo - Game Boy";

    fn id(s: &str) -> CoreId {
        CoreId::new(s).unwrap()
    }

    fn info(core: &str, exts: &[&str]) -> (CoreId, CoreInfo) {
        let text = format!("supported_extensions = \"{}\"", exts.join("|"));
        (id(core), super::super::parse_info(id(core), &text).unwrap())
    }

    #[test]
    fn custom_systems_added_masked_replaced_or_left_intact() {
        let prefs = CorePreferences::builtin();
        let official = "Sega - Mega Drive - Genesis".to_owned();
        let before = prefs.for_system(&official).to_vec();
        assert!(!before.is_empty());
        let systems = vec![
            (
                "mine".to_owned(),
                vec![id("stella"), id("stella"), id("mgba")],
            ),
            (official.clone(), vec![id("mgba")]),
        ];
        // Not masked: the official key is untouched.
        let kept = prefs.clone().with_custom_systems(&systems, &[]);
        assert_eq!(kept.for_system(&official), &before[..]);
        assert_eq!(kept.for_system("mine"), [id("stella"), id("mgba")]);
        // Masked: replaced.
        let masked = prefs.with_custom_systems(&systems, std::slice::from_ref(&official));
        assert_eq!(masked.for_system(&official), [id("mgba")]);
    }

    #[test]
    fn user_choice_survives_custom_systems_in_both_orders() {
        let mine = "mine".to_owned();
        let custom = vec![(mine.clone(), vec![id("stella"), id("mgba")])];
        let mut overrides = BTreeMap::new();
        overrides.insert(mine.clone(), "x".to_owned());
        // Overrides first: the custom system keeps its cores, the choice stays first.
        let a = CorePreferences::builtin()
            .with_overrides(&overrides)
            .with_custom_systems(&custom, &[]);
        assert_eq!(a.for_system(&mine), [id("x"), id("stella"), id("mgba")]);
        // Custom first, overrides after.
        let b = CorePreferences::builtin()
            .with_custom_systems(&custom, &[])
            .with_overrides(&overrides);
        assert_eq!(b.for_system(&mine), [id("x"), id("stella"), id("mgba")]);
        // Masked official key: the user's choice is not erased.
        let official = "Sega - Mega Drive - Genesis".to_owned();
        let mut ov = BTreeMap::new();
        ov.insert(official.clone(), "picodrive".to_owned());
        let c = CorePreferences::builtin()
            .with_overrides(&ov)
            .with_custom_systems(
                &[(official.clone(), vec![id("mgba")])],
                std::slice::from_ref(&official),
            );
        assert_eq!(c.for_system(&official), [id("picodrive"), id("mgba")]);
    }

    #[test]
    fn masked_official_with_no_core_keeps_the_official_list() {
        let official = "Sega - Mega Drive - Genesis".to_owned();
        let prefs = CorePreferences::builtin();
        let before = prefs.for_system(&official).to_vec();
        let prefs = prefs.with_custom_systems(
            &[(official.clone(), vec![])],
            std::slice::from_ref(&official),
        );
        assert_eq!(prefs.for_system(&official), &before[..]);
    }

    #[test]
    fn examined_means_listed_in_cores_toml_only() {
        let prefs = CorePreferences::builtin();
        assert!(prefs.is_examined(&id("genesis_plus_gx")));
        assert!(prefs.is_examined(&id("hatari")), "listed in [cores.*]");
        let stranger = id("some_unlisted_core");
        assert!(!prefs.is_examined(&stranger));
        let mut overrides = BTreeMap::new();
        overrides.insert("mine".to_owned(), stranger.to_string());
        let prefs = prefs
            .with_overrides(&overrides)
            .with_custom_systems(&[("mine2".to_owned(), vec![stranger.clone()])], &[]);
        assert!(!prefs.is_examined(&stranger));
    }

    #[test]
    fn an_added_core_has_facts_without_being_examined() {
        let prefs = CorePreferences::builtin();
        let mac = id("minivmac");
        let facts = prefs.added_core(&mac).expect("minivmac");
        assert_eq!(facts.computer, Some(true));
        assert!(!prefs.is_examined(&mac));
        assert_eq!(prefs.added_core(&id("some_unlisted_core")), None);
        assert_eq!(prefs.added_core(&id("hatari")), None);
        let refused = |text: &str| CorePreferences::parse(&format!("[systems]\n{text}")).is_err();
        assert!(refused("[added_cores.\"Bad Id\"]\ncomputer = true"));
        assert!(refused("[added_cores.minivmac]\ncomputr = true"));
    }

    #[test]
    fn an_added_machine_is_found_by_core_and_database() {
        let prefs = CorePreferences::parse(
            r#"
            [systems]
            [[added_machines]]
            core = "fuse"
            database = "Sinclair - ZX Spectrum"
            pretested = "automatic"
            input = "joystick"
            keyboard = "zx_spectrum"
            no_game = true
            featured_options = ["fuse_machine"]
            ports = [{ port = 0, device = 257 }]
            [[added_machines]]
            core = "b2"
            database = "Acorn - BBC Micro"
            offered = true
            options = { b2_model = "Master 128 (MOS 3.20)" }
            [[added_machines]]
            core = "px68k"
            database = "Sharp - X68000"
            required_files = ["keropi/iplrom.dat", "keropi/cgrom.dat"]
            [[added_machines]]
            core = "fbneo"
            pretested = "manual"
            "#,
        )
        .unwrap();
        let spectrum = prefs
            .added_machine(&id("fuse"), Some("Sinclair - ZX Spectrum"))
            .unwrap();
        assert_eq!(spectrum.pretested, Some(Pretested::Automatic));
        assert_eq!(spectrum.input, Some(AddedInput::Joystick));
        assert_eq!(
            spectrum.ports,
            [PortDevice {
                port: 0,
                device: 257
            }]
        );
        assert!(spectrum.no_game && !spectrum.offered && !spectrum.vfs);
        assert_eq!(prefs.added_machine(&id("fuse"), None), None);
        assert!(prefs.added_machine(&id("fbneo"), None).is_some());
        assert!(prefs.offered_machines(&id("fuse")).is_empty());
        assert_eq!(prefs.offered_machines(&id("b2")), ["Acorn - BBC Micro"]);
        assert_eq!(
            prefs.required_files(&id("px68k")),
            ["keropi/iplrom.dat", "keropi/cgrom.dat"]
        );
        assert!(!prefs.is_examined(&id("fuse")));
    }

    #[test]
    fn a_wrong_added_machine_is_refused() {
        let parse = |entry: &str| {
            CorePreferences::parse(&format!("[systems]\n[[added_machines]]\n{entry}"))
        };
        assert!(parse("core = \"b2\"").is_ok());
        for entry in [
            "database = \"x\"",
            "core = \"Bad Id\"",
            "core = \"b2\"\nunknown = 1",
            "core = \"b2\"\npretested = \"both\"",
            "core = \"b2\"\noffered = true",
            "core = \"b2\"\noptions = { \"bad key\" = \"1\" }",
            "core = \"b2\"\nports = [{ port = 8, device = 1 }]",
            "core = \"b2\"\nrequired_files = [\"../x\"]",
            "core = \"b2\"\nrequired_files = [\"/x\"]",
            "core = \"b2\"\n[[added_machines]]\ncore = \"b2\"",
            "core = \"b2\"\ndatabase = \"x\"\npretested = \"manual\"\n\
             [[added_machines]]\ncore = \"b2\"\ndatabase = \"x\"\npretested = \"automatic\"",
        ] {
            assert!(parse(entry).is_err(), "{entry}");
        }
    }

    /// The entry of `cores.toml` for a machine.
    fn builtin_machine(core: &str, database: &str) -> AddedMachine {
        CorePreferences::builtin()
            .added_machine(&id(core), Some(database))
            .unwrap_or_else(|| panic!("no entry for {core} / {database}"))
            .clone()
    }

    fn pairs(options: &BTreeMap<String, String>) -> Vec<(&str, &str)> {
        options
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect()
    }

    #[test]
    fn the_machines_of_cores_toml_are_known_to_the_library() {
        let table = include_str!("../../../emu-library/data/libretro_ids.toml");
        let machines = CorePreferences::builtin().machines;
        assert!(!machines.is_empty());
        for m in &machines {
            if let Some(database) = &m.database {
                let line = format!("database = \"{database}\"");
                assert!(table.lines().any(|l| l == line), "{} / {database}", m.core);
            }
            assert_ne!(m.keyboard.as_deref().map(str::trim), Some(""), "{}", m.core);
        }
    }

    #[test]
    fn the_machines_of_cores_toml_make_no_core_examined() {
        let (before, _) = BUILTIN.split_once("[[added_machines]]").unwrap();
        let without = CorePreferences::parse(before).unwrap();
        assert!(without.machines.is_empty());
        assert_eq!(CorePreferences::builtin().examined, without.examined);
    }

    #[test]
    fn the_four_careful_machines_have_their_settings() {
        let spectrum = builtin_machine("fuse", "Sinclair - ZX Spectrum");
        let cursor = PortDevice {
            port: 0,
            device: 257,
        };
        assert_eq!(spectrum.ports, [cursor]);
        assert_eq!(spectrum.input, Some(AddedInput::Joystick));
        assert_eq!(spectrum.keyboard.as_deref(), Some("zx_spectrum"));
        assert_eq!(spectrum.featured_options, ["fuse_machine"]);
        assert!(spectrum.options.is_empty());
        let plus3 = builtin_machine("fuse", "Sinclair - ZX Spectrum +3");
        assert_eq!(pairs(&plus3.options), [("fuse_machine", "Spectrum +3")]);
        assert_eq!((plus3.ports, plus3.pretested), (vec![cursor], None));

        let atari = builtin_machine("atari800", "Atari - 8-bit Family");
        assert_eq!(atari.input, Some(AddedInput::Joystick));
        assert_eq!(atari.keyboard.as_deref(), Some("atari800"));
        assert_eq!(atari.featured_options, ["atari800_system"]);
        assert!(atari.options.is_empty(), "the model is never forced");

        let thomson = builtin_machine("theodore", "Thomson - MOTO");
        assert_eq!(pairs(&thomson.options), [("theodore_autorun", "enabled")]);
        assert_eq!(
            pairs(&thomson.copy_options),
            [
                ("theodore_floppy_write_protect", "disabled"),
                ("theodore_tape_write_protect", "disabled")
            ]
        );
        assert_eq!(thomson.keyboard.as_deref(), Some("thomson"));
        assert_eq!(thomson.featured_options, ["theodore_rom"]);

        let apple = builtin_machine("applewin", "Apple - II");
        assert!(apple.options.is_empty());
        assert_eq!(
            pairs(&apple.copy_options),
            [("applewin_floppy_write_protect", "disabled")]
        );
        assert_eq!(apple.keyboard.as_deref(), Some("apple2"));
        assert_eq!(apple.featured_options, ["applewin_machine"]);
        for m in [&thomson, &apple] {
            assert_eq!(m.input, None, "{}: the keyboard", m.core);
        }
        for m in [&spectrum, &atari, &thomson, &apple] {
            assert_eq!(m.pretested, Some(Pretested::Automatic), "{}", m.core);
        }
    }

    #[test]
    fn the_other_machines_have_their_settings() {
        let port = |port, device| [PortDevice { port, device }];
        let zx81 = builtin_machine("81", "Sinclair - ZX 81");
        assert_eq!(zx81.ports, port(1, 259));
        assert_eq!(pairs(&zx81.options), [("81_sound", "auto")]);
        let pc88 = builtin_machine("quasi88", "NEC - PC-88");
        assert_eq!(pairs(&pc88.options), [("q88_basic_mode", "N88 V1S")]);
        assert_eq!(
            pairs(&pc88.copy_options),
            [("q88_save_to_disk_image", "enabled")]
        );
        assert_eq!(pc88.featured_options, ["q88_basic_mode"]);
        let msx2 = builtin_machine("fmsx", "Microsoft - MSX2");
        assert_eq!(pairs(&msx2.options), [("fmsx_mode", "MSX2")]);
        assert_eq!(
            pairs(&msx2.copy_options),
            [("fmsx_flush_disk", "Immediate")]
        );
        assert_eq!(msx2.ports, port(0, 3));
        let msx = builtin_machine("fmsx", "Microsoft - MSX");
        assert_eq!(pairs(&msx.options), [("fmsx_mode", "MSX1")]);
        assert_eq!(msx.copy_options, msx2.copy_options);
        assert_eq!((msx.ports, msx.pretested), (msx2.ports, None));
        let blue = builtin_machine("bluemsx", "Microsoft - MSX2");
        assert_eq!(blue.featured_options, ["bluemsx_msxtype"]);
        let svi = builtin_machine("bluemsx", "Spectravideo - SVI-318 - SVI-328");
        assert_eq!(
            pairs(&svi.options),
            [("bluemsx_msxtype", "SVI - Spectravideo SVI-328")]
        );
        assert_eq!(svi.featured_options, ["bluemsx_msxtype"]);
        assert_eq!(svi.pretested, None);
        let towns = builtin_machine("geartowns", "Fujitsu - FM Towns");
        assert!(towns.vfs && towns.session);
        let vic = builtin_machine("vice_xvic", "Commodore - VIC-20");
        assert_eq!(vic.keyboard.as_deref(), Some("c64"));
        let c128 = builtin_machine("vice_x128", "Commodore - 128");
        assert_eq!(pairs(&c128.options), [("vice_keyboard_keymap", "symbolic")]);
        assert_eq!(c128.keyboard.as_deref(), Some("c64"));
        let bbc = builtin_machine("b2", "Acorn - BBC Micro");
        assert_eq!(
            pairs(&bbc.options),
            [
                ("b2_autoboot", "true"),
                ("b2_model", "Master 128 (MOS 3.20)")
            ]
        );
    }

    /// Neither has a label nor starts without a game; the user tries them.
    #[test]
    fn the_x68000_and_the_macintosh_have_their_settings() {
        let x68000 = builtin_machine("px68k", "Sharp - X68000");
        assert_eq!(x68000.input, Some(AddedInput::Joystick));
        assert_eq!(x68000.keyboard.as_deref(), Some("x68000"));
        assert_eq!(
            x68000.required_files,
            ["keropi/iplrom.dat", "keropi/cgrom.dat"]
        );
        // The disks of the previous game are neither noted nor put back.
        assert_eq!(
            pairs(&x68000.options),
            [
                ("px68k_save_fdd_path", "disabled"),
                ("px68k_save_hdd_path", "disabled")
            ]
        );
        assert_eq!(
            x68000.featured_options,
            ["px68k_cpuspeed", "px68k_ramsize", "px68k_disk_drive"]
        );

        let mac = builtin_machine("minivmac", "Apple - Macintosh");
        assert!(mac.offered && mac.vfs);
        assert_eq!(mac.input, None, "the keyboard");
        assert_eq!(mac.keyboard.as_deref(), Some("macintosh"));
        assert!(mac.required_files.is_empty(), "« Lancer quand même » stays");
        assert!(mac.options.is_empty());
        for m in [&x68000, &mac] {
            assert_eq!((m.pretested, m.no_game), (None, false), "{}", m.core);
            assert!(!m.session, "{}: opened for every computer", m.core);
        }
    }

    #[test]
    fn machines_offered_without_a_game_and_their_labels() {
        let prefs = CorePreferences::builtin();
        assert_eq!(prefs.offered_machines(&id("b2")), ["Acorn - BBC Micro"]);
        assert_eq!(
            prefs.offered_machines(&id("vice_x128")),
            ["Commodore - 128"]
        );
        let cores = |keep: &dyn Fn(&AddedMachine) -> bool| -> BTreeSet<String> {
            let kept = prefs.machines.iter().filter(|m| keep(m));
            kept.map(|m| m.core.clone()).collect()
        };
        let set = |ids: &[&str]| ids.iter().map(|s| (*s).to_owned()).collect::<BTreeSet<_>>();
        assert_eq!(cores(&|m| m.offered), set(&["b2", "minivmac", "vice_x128"]));
        // The eight machines of the « Ordinateurs » menu, without the Spectrum +3.
        let menu: BTreeSet<_> = prefs
            .machines
            .iter()
            .filter(|m| m.no_game)
            .map(|m| (m.core.as_str(), m.database.as_deref().unwrap_or_default()))
            .collect();
        assert_eq!(
            menu,
            BTreeSet::from([
                ("applewin", "Apple - II"),
                ("atari800", "Atari - 8-bit Family"),
                ("b2", "Acorn - BBC Micro"),
                ("fuse", "Sinclair - ZX Spectrum"),
                ("quasi88", "NEC - PC-88"),
                ("theodore", "Thomson - MOTO"),
                ("vice_x128", "Commodore - 128"),
                ("vice_xvic", "Commodore - VIC-20"),
            ])
        );
        assert_eq!(cores(&|m| m.session), set(&["geartowns"]));
        assert_eq!(cores(&|m| !m.required_files.is_empty()), set(&["px68k"]));
        assert_eq!(
            prefs.required_files(&id("px68k")),
            ["keropi/iplrom.dat", "keropi/cgrom.dat"]
        );
        assert_eq!(
            cores(&|m| m.pretested == Some(Pretested::Manual)),
            set(&[
                "fbneo",
                "handy",
                "mame2003_plus",
                "mednafen_pce_fast",
                "neocd",
                "puae"
            ])
        );
        let pce_cd = builtin_machine("mednafen_pce_fast", "NEC - PC Engine CD - TurboGrafx-CD");
        assert_eq!(pce_cd.pretested, Some(Pretested::Manual));
        // The keyboard of the ZX81 on port 2 waits for the test with the real core.
        assert_eq!(builtin_machine("81", "Sinclair - ZX 81").pretested, None);
        for core in ["fbneo", "mame2003_plus"] {
            assert!(prefs.added_machine(&id(core), None).is_some(), "{core}");
        }
    }

    /// Snapshot of the save-path keys of every core (ADR 0025 §10): changing one of them changes where saves
    /// live and requires a save migration in the version that does it.
    #[test]
    fn save_keys_snapshot() {
        let prefs = CorePreferences::builtin();
        let mut lines = Vec::new();
        for core in &prefs.examined {
            let media = match prefs.media_policy(core) {
                CoreMediaPolicy::Direct => "direct",
                CoreMediaPolicy::WorkingCopy => "working_copy",
            };
            let scope = match prefs.save_scope(core) {
                SaveScopePref::Core => "core",
                SaveScopePref::Game => "game",
            };
            lines.push(format!(
                "{core}|{media}|{scope}|{}|{}",
                prefs.save_family(core).unwrap_or_default(),
                prefs.game_save_patterns(core).join(",")
            ));
        }
        assert_eq!(lines.join("\n"), SAVE_KEYS_SNAPSHOT.trim());
    }

    const SAVE_KEYS_SNAPSHOT: &str = "\
bsnes|direct|core||\n\
cap32|direct|game||*.sav\n\
dosbox_pure|working_copy|core||{game}.pure.zip,{game}-*.sav\n\
fceumm|direct|core||\n\
gambatte|direct|core||\n\
genesis_plus_gx|direct|core||{game}.brm\n\
gpsp|direct|core||\n\
hatari|working_copy|core||\n\
hatarib|direct|core||\n\
mednafen_psx|direct|core|psx-memcard|{game}.srm,{game}.*.mcr\n\
mesen|direct|core||\n\
mesen-s|direct|core||\n\
mgba|direct|core||\n\
nestopia|direct|core||\n\
opera|direct|core||opera/per_game/{game}.*.srm\n\
pcsx_rearmed|direct|core|psx-memcard|{game}.srm\n\
picodrive|direct|core||\n\
puae|working_copy|core||{game}.save*.adf\n\
puae2021|working_copy|core||{game}.save*.adf\n\
sameboy|direct|core||\n\
snes9x|direct|core||\n\
swanstation|direct|core|psx-memcard|{game}.srm\n\
vbam|direct|core||\n\
vice_x64|working_copy|core||{game}.save*.d64\n\
vice_x64sc|working_copy|core||{game}.save*.d64";

    #[test]
    fn builtin_parses_with_expected_recommendations() {
        assert!(CorePreferences::parse(BUILTIN).is_ok());
        let prefs = CorePreferences::builtin();
        let first = |s: &str| prefs.for_system(s)[0].to_string();
        assert_eq!(first("Sega - Mega Drive - Genesis"), "genesis_plus_gx");
        assert_eq!(first("Sega - Master System - Mark III"), "genesis_plus_gx");
        assert_eq!(first("Sega - Game Gear"), "genesis_plus_gx");
        assert_eq!(
            first("Nintendo - Super Nintendo Entertainment System"),
            "snes9x"
        );
        assert_eq!(first(GB), "gambatte");
        assert_eq!(first("Nintendo - Game Boy Color"), "gambatte");
        assert_eq!(first("Nintendo - Nintendo Entertainment System"), "mesen");
        assert_eq!(first("Atari - ST"), "hatari");
        assert_eq!(prefs.for_system("Atari - ST")[1].to_string(), "hatarib");
        // 8 systems of 1.0 / 2.0, Mega CD (2.1), Amiga (3.0), DOS (4.0), CPC and C64 (5.0), GBA and 32X (6.0),
        // PlayStation and 3DO (7.0).
        assert_eq!(prefs.systems().count(), 17);
        let dos: Vec<String> = prefs
            .for_system("DOS")
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            dos,
            ["dosbox_pure"],
            "ADR 0018 §1: dosbox_core / dosbox_svn by hand only"
        );
        assert_eq!(first("Commodore - Amiga"), "puae");
        assert_eq!(
            prefs.for_system("Commodore - Amiga")[1].to_string(),
            "puae2021"
        );
        let mcd: Vec<String> = prefs
            .for_system("Sega - Mega-CD - Sega CD")
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(mcd, ["genesis_plus_gx", "picodrive"]);
        assert!(prefs.for_system("Unknown").is_empty());
    }

    #[test]
    fn core_properties() {
        let prefs = CorePreferences::builtin();
        assert_eq!(
            prefs.media_policy(&id("hatari")),
            CoreMediaPolicy::WorkingCopy
        );
        assert_eq!(prefs.media_policy(&id("hatarib")), CoreMediaPolicy::Direct);
        assert_eq!(prefs.media_policy(&id("gambatte")), CoreMediaPolicy::Direct);
        assert_eq!(
            prefs.frontend_options(&id("hatari")),
            [("hatari_vkbd".to_owned(), "disabled".to_owned())]
        );
        assert_eq!(
            prefs.frontend_options(&id("genesis_plus_gx")),
            [(
                "genesis_plus_gx_system_bram".to_owned(),
                "per game".to_owned()
            )]
        );
        assert_eq!(
            prefs.media_policy(&id("genesis_plus_gx")),
            CoreMediaPolicy::Direct
        );
        assert!(prefs.frontend_options(&id("hatarib")).is_empty());
        assert!(prefs.frontend_options(&id("snes9x")).is_empty());
        // Overrides keep the per-core properties.
        let overrides = BTreeMap::from([("Atari - ST".to_owned(), "hatarib".to_owned())]);
        let prefs = prefs.with_overrides(&overrides);
        assert_eq!(
            prefs.media_policy(&id("hatari")),
            CoreMediaPolicy::WorkingCopy
        );

        let parse = |t: &str| CorePreferences::parse(t);
        assert!(parse("[systems]\n[cores.x]\nmedia = \"copy\"\n").is_err());
        assert!(parse("[systems]\n[cores.x]\nother = 1\n").is_err());
        assert!(parse("[systems]\n[cores.\"../x\"]\n").is_err());
        assert!(parse("[systems]\n[cores.x]\noptions = { \"a b\" = \"1\" }\n").is_err());
        assert!(parse("[systems]\n[cores.x]\noptions = { a = 1 }\n").is_err());
        let p = parse("[systems]\n[cores.x]\noptions = { b = \"2\", a = \"1\" }\n").unwrap();
        assert_eq!(p.media_policy(&id("x")), CoreMediaPolicy::Direct);
        assert_eq!(
            p.frontend_options(&id("x")),
            [("a".into(), "1".into()), ("b".into(), "2".into())]
        );
    }

    #[test]
    fn choice() {
        let prefs = CorePreferences::builtin();
        let infos = BTreeMap::from([info("sameboy", &["gb", "gbc"]), info("zz", &["gb"])]);
        let none = BTreeMap::new();
        assert_eq!(
            choose_core(Some(GB), Some("gb"), &[], &none, &prefs),
            CoreChoice::Install(id("gambatte"))
        );
        assert_eq!(
            choose_core(Some(GB), None, &[id("mgba"), id("sameboy")], &none, &prefs),
            CoreChoice::Installed(id("sameboy"))
        );
        // Unknown system: falls back to extensions, first installed id in order.
        assert_eq!(
            choose_core(
                Some("Other"),
                Some(".GB"),
                &[id("zz"), id("sameboy")],
                &infos,
                &prefs
            ),
            CoreChoice::Installed(id("sameboy"))
        );
        assert_eq!(
            choose_core(None, Some("nes"), &[id("sameboy")], &infos, &prefs),
            CoreChoice::Unknown
        );
        assert_eq!(
            choose_core(None, None, &[], &none, &prefs),
            CoreChoice::Unknown
        );
    }

    #[test]
    fn overrides_go_first() {
        let overrides = BTreeMap::from([
            (GB.to_owned(), "sameboy".to_owned()),
            ("New - System".to_owned(), "newcore".to_owned()),
            ("Nintendo - Game Boy Color".to_owned(), "../bad".to_owned()),
        ]);
        let prefs = CorePreferences::builtin().with_overrides(&overrides);
        let names = |s: &str| -> Vec<String> {
            prefs
                .for_system(s)
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(names(GB), ["sameboy", "gambatte", "mgba"]);
        assert_eq!(names("New - System"), ["newcore"]);
        assert_eq!(names("Nintendo - Game Boy Color")[0], "gambatte");
        assert_eq!(
            choose_core(Some(GB), None, &[id("gambatte")], &BTreeMap::new(), &prefs),
            CoreChoice::Installed(id("gambatte"))
        );
        assert_eq!(
            choose_core(Some(GB), None, &[], &BTreeMap::new(), &prefs),
            CoreChoice::Install(id("sameboy"))
        );
    }

    #[test]
    fn amiga_cores() {
        let prefs = CorePreferences::builtin();
        for core in ["puae", "puae2021"] {
            let c = id(core);
            assert_eq!(prefs.media_policy(&c), CoreMediaPolicy::WorkingCopy);
            assert_eq!(prefs.media_direct(&c), ["ipf", "lha"]);
            assert_eq!(prefs.game_save_patterns(&c), ["{game}.save*.adf"]);
            let builtin = prefs.builtin_firmware(&c).unwrap();
            assert_eq!(builtin.label.fr, "AROS (intégré au core)");
            assert!(builtin.notice.en.contains("AROS Public License 1.1"));
            let req = prefs.required_firmware(&c, "Commodore - Amiga").unwrap();
            assert_eq!(req.system, "Commodore - Amiga");
            assert_eq!(req.variant, FirmwareVariant::Model);
            assert_eq!(req.default, "A500");
            assert_eq!(
                req.fallback,
                Some(FirmwareFallback::Option {
                    option: "puae_kickstart".into(),
                    value: "aros".into()
                })
            );
            // ADR 0017 §Contexte: every model preset of puae.
            let expected = [
                ("A500OG", "kick34005.A500"),
                ("A500", "kick34005.A500"),
                ("A500ECS", "kick34005.A500"),
                ("A2000OG", "kick34005.A500"),
                ("A500PLUS", "kick37175.A500"),
                ("A600OG", "kick40063.A600"),
                ("A600", "kick40063.A600"),
                ("A2000", "kick40063.A600"),
                ("A1200OG", "kick40068.A1200"),
                ("A1200", "kick40068.A1200"),
                ("A4030", "kick40068.A4000"),
                ("A4040", "kick40068.A4000"),
            ];
            assert_eq!(req.files.len(), expected.len());
            for (model, file) in expected {
                assert_eq!(req.files[model], file, "{core} {model}");
            }
            assert!(prefs.required_firmware(&c, "Atari - ST").is_none());
            assert_eq!(
                prefs.frontend_options(&c),
                [
                    (
                        "puae_floppy_write_redirect".to_owned(),
                        "disabled".to_owned()
                    ),
                    ("puae_mapper_mouse_toggle".to_owned(), "---".to_owned()),
                    ("puae_mapper_select".to_owned(), "---".to_owned()),
                    ("puae_physicalmouse".to_owned(), "enabled".to_owned()),
                ]
            );
        }
        assert!(prefs.recommended_on(&id("puae")).is_empty());
        assert_eq!(
            prefs.recommended_on(&id("puae2021")),
            [Platform::MacosX86_64]
        );
        // Cores without the 3.0 keys.
        let hatari = id("hatari");
        assert!(prefs.media_direct(&hatari).is_empty());
        assert!(prefs.game_save_patterns(&hatari).is_empty());
        assert!(prefs.builtin_firmware(&hatari).is_none());
        assert!(prefs.recommended_on(&id("unknown")).is_empty());
    }

    #[test]
    fn v3_keys_are_checked() {
        let parse = |t: &str| CorePreferences::parse(&format!("[systems]\n[cores.x]\n{t}"));
        let builtin = "builtin_firmware = { label = { fr = \"L\", en = \"L\" }, notice = { fr = \"N\", en = \"N\" } }\n";
        let table = |extra: &str| {
            format!(
                "{builtin}[cores.x.required_firmware.S]\nvariant = \"region\"\ndefault = \"E\"\n{extra}\
                 [cores.x.required_firmware.S.files]\nE = \"bios_E.bin\"\nU = \"sub/bios_U.bin\"\n"
            )
        };
        let ok = parse(&table("fallback = { option = \"o\", value = \"v\" }\n")).unwrap();
        let req = ok.required_firmware(&id("x"), "S").unwrap();
        assert_eq!(req.variant, FirmwareVariant::Region);
        assert_eq!(req.files.len(), 2);
        assert!(parse(&table("")).is_ok());
        // Unknown default, unsafe path, fallback without builtin firmware, bad fallback option.
        assert!(parse(&table("").replace("default = \"E\"", "default = \"J\"")).is_err());
        assert!(parse(&table("").replace("sub/bios_U.bin", "../x")).is_err());
        assert!(parse(&table("").replace("sub/bios_U.bin", "/abs")).is_err());
        assert!(
            parse(&table("fallback = { option = \"o\", value = \"v\" }\n").replace(builtin, ""))
                .is_err()
        );
        assert!(parse(&table("fallback = { option = \"a b\", value = \"v\" }\n")).is_err());
        assert!(parse(&table("").replace("variant = \"region\"", "variant = \"os\"")).is_err());
        assert!(parse("builtin_firmware = { label = { fr = \"\", en = \"L\" }, notice = { fr = \"N\", en = \"N\" } }\n").is_err());
        // media_direct: lower-cased, deduplicated, plain extensions only.
        let p = parse("media_direct = [\"IPF\", \"ipf\", \"lha\"]\n").unwrap();
        assert_eq!(p.media_direct(&id("x")), ["ipf", "lha"]);
        assert!(parse("media_direct = [\".ipf\"]\n").is_err());
        assert!(parse("media_direct = [\"\"]\n").is_err());
        // game_saves: file-name patterns only.
        assert!(parse("game_saves = [\"{game}.brm\"]\n").is_ok());
        // A pattern without `{game}` needs save_scope = "game".
        assert!(parse("game_saves = [\"*.sav\"]\n").is_err());
        assert!(parse("save_scope = \"core\"\ngame_saves = [\"*.sav\"]\n").is_err());
        assert!(parse("save_scope = \"game\"\ngame_saves = [\"*.sav\"]\n").is_ok());
        for bad in [
            "*",
            "a/b",
            "a\\\\b",
            "../x",
            "{game}*.*",
            "{other}.sav",
            "",
            "x.",
            "c:x",
        ] {
            assert!(
                parse(&format!("game_saves = [\"{bad}\"]\n")).is_err(),
                "{bad}"
            );
        }
        // recommended_on: known OS names only.
        let p = parse("recommended_on = [\"macos\", \"linux\", \"macos\"]\n").unwrap();
        assert_eq!(
            p.recommended_on(&id("x")),
            [Platform::MacosX86_64, Platform::LinuxX86_64]
        );
        assert!(parse("recommended_on = [\"mac\"]\n").is_err());
    }

    #[test]
    fn dos_core() {
        let prefs = CorePreferences::builtin();
        let c = id("dosbox_pure");
        assert_eq!(prefs.media_policy(&c), CoreMediaPolicy::WorkingCopy);
        assert_eq!(
            prefs.media_direct(&c),
            ["zip", "dosz", "iso", "cue", "chd", "ins"]
        );
        assert_eq!(prefs.folder_policy(&c), Some(FolderPolicy::Snapshot));
        assert!(prefs.provides_vfs(&c));
        assert!(prefs.analog(&c));
        assert_eq!(
            prefs.game_save_patterns(&c),
            ["{game}.pure.zip", "{game}-*.sav"]
        );
        assert_eq!(prefs.system_caches(&c), ["DOSBoxPureMidiCache.txt"]);
        assert_eq!(
            prefs.frontend_options(&c),
            [("dosbox_pure_midi".to_owned(), "disabled".to_owned())]
        );
        assert!(prefs.builtin_firmware(&c).is_none());
        assert!(prefs.required_firmware(&c, "DOS").is_none());
        let featured = prefs.featured_options(&c, "DOS");
        assert_eq!(
            featured,
            [
                "dosbox_pure_cycles",
                "dosbox_pure_memory_size",
                "dosbox_pure_cpu_type",
                "dosbox_pure_machine",
                "dosbox_pure_sblaster_type",
                "dosbox_pure_midi",
                "dosbox_pure_keyboard_layout",
                "dosbox_pure_mouse_speed_factor",
            ]
        );
        assert!(prefs.featured_options(&c, "Commodore - Amiga").is_empty());
        assert!(prefs.featured_options(&id("unknown"), "DOS").is_empty());
        let layout = prefs.layout_option(&c).unwrap();
        assert_eq!(layout.option, "dosbox_pure_keyboard_layout");
        assert_eq!(layout.fallback, "us");
        assert_eq!(layout.map.len(), 8);
        for (locale, value) in [
            (Some("fr-FR"), "fr"),
            (Some("fr_FR.UTF-8"), "fr"),
            (Some("fr-BE"), "be"),
            (Some("fr_be"), "be"),
            (Some("fr-CH"), "sf"),
            (Some("de-CH"), "sg"),
            (Some("de-AT"), "gr"),
            (Some("en-GB"), "uk"),
            (Some("en-US"), "us"),
            (Some("es-ES"), "sp"),
            (Some("it"), "it"),
            (Some("ja-JP"), "us"),
            (Some("C"), "us"),
            (Some(""), "us"),
            (None, "us"),
        ] {
            assert_eq!(layout.value_for(locale), value, "{locale:?}");
        }
        // Cores without the 4.0 keys keep the 3.0 behaviour.
        for core in ["puae", "hatari", "genesis_plus_gx", "unknown"] {
            let c = id(core);
            assert_eq!(prefs.folder_policy(&c), None, "{core}");
            assert!(!prefs.provides_vfs(&c), "{core}");
            assert!(!prefs.analog(&c), "{core}");
            assert!(prefs.system_caches(&c).is_empty(), "{core}");
            assert!(prefs.layout_option(&c).is_none(), "{core}");
        }
    }

    #[test]
    fn v4_keys_are_checked() {
        let parse = |t: &str| CorePreferences::parse(&format!("[systems]\n[cores.x]\n{t}"));
        let p = parse(
            "folders = \"snapshot\"\nvfs = true\nanalog = true\n\
             system_caches = [\"a.txt\", \"a.txt\", \"B-c_d\"]\n\
             featured_options = { S = [\"o2\", \"o1\", \"o2\"], T = [] }\n",
        )
        .unwrap();
        let x = id("x");
        assert_eq!(p.folder_policy(&x), Some(FolderPolicy::Snapshot));
        assert!(p.provides_vfs(&x) && p.analog(&x));
        assert_eq!(p.system_caches(&x), ["a.txt", "B-c_d"]);
        assert_eq!(p.featured_options(&x, "S"), ["o2", "o1"]);
        assert!(p.featured_options(&x, "T").is_empty());
        assert!(p.featured_options(&x, "U").is_empty());
        assert!(parse("folders = \"copy\"\n").is_err());
        assert!(parse("vfs = \"yes\"\n").is_err());
        assert!(parse("analog = 1\n").is_err());
        for bad in ["../x", "a/b", "a\\\\b", ".hidden", "", "c:x", "a b"] {
            assert!(
                parse(&format!("system_caches = [\"{bad}\"]\n")).is_err(),
                "{bad}"
            );
        }
        assert!(parse("featured_options = { S = [\"a b\"] }\n").is_err());
        assert!(parse("featured_options = { S = \"o\" }\n").is_err());
        // layout_option.
        let layout = |t: &str| parse(&format!("layout_option = {{ {t} }}\n"));
        let ok =
            layout("option = \"k\", fallback = \"us\", map = { fr = \"fr\", \"pt-BR\" = \"br\" }")
                .unwrap();
        let l = ok.layout_option(&x).unwrap();
        assert_eq!(l.value_for(Some("pt_BR")), "br");
        assert_eq!(l.value_for(Some("pt-PT")), "us");
        assert!(layout("option = \"k\", fallback = \"us\"").is_ok());
        assert!(layout("option = \"a b\", fallback = \"us\"").is_err());
        assert!(layout("option = \"k\", fallback = \"\"").is_err());
        assert!(layout("option = \"k\", fallback = \" us\"").is_err());
        assert!(layout("option = \"k\"").is_err());
        assert!(layout("option = \"k\", fallback = \"us\", map = { \"fr_FR\" = \"fr\" }").is_err());
        assert!(layout("option = \"k\", fallback = \"us\", map = { \"fr-\" = \"fr\" }").is_err());
        assert!(layout("option = \"k\", fallback = \"us\", map = { fr = \"\" }").is_err());
        assert!(
            layout("option = \"k\", fallback = \"us\", map = { fr = \"fr\", FR = \"x\" }").is_err()
        );
        assert!(layout("option = \"k\", fallback = \"us\", other = 1").is_err());
    }

    /// `cores.toml` and emu-library's `systems.toml` share their system keys (libretro database names): every
    /// catalogued system has cores and every system of `cores.toml` is catalogued. Read from disk (no crate
    /// dependency between emu-assets and emu-library).
    #[test]
    fn systems_match_the_library_catalogue() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../emu-library/data/systems.toml"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let catalogue: toml::Table = toml::from_str(&text).unwrap();
        let databases: std::collections::BTreeSet<&str> = catalogue["system"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["database"].as_str().unwrap())
            .collect();
        let prefs = CorePreferences::builtin();
        let ours: std::collections::BTreeSet<&str> = prefs.systems().map(|(s, _)| s).collect();
        assert_eq!(ours, databases);
        assert!(ours.contains("DOS"));
        assert!(prefs.systems().all(|(_, cores)| !cores.is_empty()));
    }

    #[test]
    fn six_zero_keys_of_the_real_file() {
        let prefs = CorePreferences::builtin();
        assert_eq!(
            prefs.for_system("Nintendo - Game Boy Advance"),
            [id("mgba"), id("gpsp"), id("vbam")]
        );
        assert_eq!(prefs.for_system("Sega - 32X"), [id("picodrive")]);
        assert_eq!(
            prefs.for_system("Sega - Mega-CD - Sega CD"),
            [id("genesis_plus_gx"), id("picodrive")]
        );
        let gpgx = id("genesis_plus_gx");
        assert_eq!(prefs.game_save_patterns(&gpgx), ["{game}.brm"]);
        assert_eq!(prefs.media_direct(&gpgx), ["cue", "chd", "iso"]);
        assert_eq!(prefs.media_direct(&id("picodrive")), ["cue", "chd", "iso"]);
        assert_eq!(prefs.media_policy(&gpgx), CoreMediaPolicy::Direct);
        let mcd = "Sega - Mega-CD - Sega CD";
        for core in [&gpgx, &id("picodrive")] {
            let req = prefs.required_firmware(core, mcd).unwrap();
            assert_eq!(req.variant, FirmwareVariant::Region);
            assert_eq!(req.default, "usa");
            assert_eq!(req.files["europe"], "bios_CD_E.bin");
            assert_eq!(req.files["usa"], "bios_CD_U.bin");
            assert_eq!(req.files["japan"], "bios_CD_J.bin");
            assert!(req.fallback.is_none());
            // Never a CD BIOS table for the other systems of the same cores.
            assert!(
                prefs
                    .required_firmware(core, "Sega - Mega Drive - Genesis")
                    .is_none()
            );
            assert!(prefs.required_firmware(core, "Sega - 32X").is_none());
        }
        assert!(
            prefs
                .required_firmware(&id("mgba"), "Nintendo - Game Boy Advance")
                .is_none()
        );
        assert!(prefs.builtin_firmware(&id("picodrive")).is_some());
        assert!(prefs.builtin_firmware(&gpgx).is_none());
        assert_eq!(prefs.featured_options(&gpgx, mcd).len(), 4);
        assert!(
            prefs
                .featured_options(&gpgx, "Sega - Mega Drive - Genesis")
                .is_empty()
        );
        assert_eq!(
            prefs.featured_options(&id("picodrive"), "Sega - 32X").len(),
            4
        );
        assert_eq!(
            prefs
                .featured_options(&id("mgba"), "Nintendo - Game Boy Advance")
                .len(),
            5
        );
    }

    #[test]
    fn five_zero_keys_of_the_real_file() {
        let prefs = CorePreferences::builtin();
        let cap32 = id("cap32");
        assert_eq!(
            prefs.for_system("Amstrad - CPC"),
            std::slice::from_ref(&cap32)
        );
        assert_eq!(
            prefs.for_system("Commodore - 64"),
            [id("vice_x64"), id("vice_x64sc")]
        );
        assert_eq!(prefs.save_scope(&cap32), SaveScopePref::Game);
        assert_eq!(prefs.save_scope(&id("vice_x64")), SaveScopePref::Core);
        assert_eq!(prefs.save_scope(&id("unknown")), SaveScopePref::Core);
        assert_eq!(prefs.game_save_patterns(&cap32), ["*.sav"]);
        assert_eq!(prefs.media_policy(&cap32), CoreMediaPolicy::Direct);
        assert_eq!(prefs.m3u_launch(&cap32), Some(M3uLaunchPref::Command));
        assert_eq!(
            prefs.m3u_launch(&id("vice_x64")),
            Some(M3uLaunchPref::Program)
        );
        assert_eq!(prefs.m3u_launch(&id("puae")), None);
        assert!(prefs.fastforward_override(&cap32));
        assert!(!prefs.fastforward_override(&id("puae")));
        assert!(!prefs.variable_state_size(&cap32));
        assert_eq!(
            prefs.options_by_extension(&cap32, "CPR"),
            [("cap32_model".to_owned(), "6128+".to_owned())]
        );
        assert!(prefs.options_by_extension(&cap32, "dsk").is_empty());
        assert!(prefs.options_by_extension(&id("x"), "cpr").is_empty());
        let actions = prefs.actions(&cap32);
        assert_eq!(actions.tape_play.as_deref(), Some("HOME"));
        assert_eq!(actions.tape_stop.as_deref(), Some("END"));
        assert_eq!(actions.tape_rewind.as_deref(), Some("PAGEUP"));
        assert!(!actions.is_empty());
        assert!(prefs.actions(&id("puae")).is_empty());
        let layout = prefs.layout_option(&cap32).unwrap();
        assert_eq!(layout.option, "cap32_lang_layout");
        assert_eq!(layout.value_for(Some("fr_FR.UTF-8")), "french");
        assert_eq!(layout.value_for(Some("es-ES")), "spanish");
        for locale in ["fr-BE", "en-GB", "de"] {
            let expected = if locale == "fr-BE" {
                "french"
            } else {
                "english"
            };
            assert_eq!(layout.value_for(Some(locale)), expected, "{locale}");
        }
        assert!(prefs.builtin_firmware(&cap32).is_some());
        assert_eq!(
            prefs
                .featured_options(&cap32, "Amstrad - CPC")
                .first()
                .map(String::as_str),
            Some("cap32_model")
        );
        // VICE: x64sc is a copy of x64.
        let (x64, x64sc) = (id("vice_x64"), id("vice_x64sc"));
        assert!(prefs.variable_state_size(&x64) && prefs.variable_state_size(&x64sc));
        assert!(prefs.builtin_firmware(&x64).is_some());
        assert_eq!(prefs.cores[&x64], prefs.cores[&x64sc]);
        assert_eq!(prefs.actions(&x64).tape_play.as_deref(), Some("F13"));
        assert_eq!(prefs.game_save_patterns(&x64), ["{game}.save*.d64"]);
        assert_eq!(prefs.media_policy(&x64), CoreMediaPolicy::WorkingCopy);
        assert!(prefs.frontend_options(&x64).contains(&(
            "vice_mapper_datasette_start".to_owned(),
            "RETROK_F13".to_owned()
        )));
        assert_eq!(prefs.featured_options(&x64, "Commodore - 64").len(), 7);
    }

    #[test]
    fn five_zero_keys_validation() {
        let parse = |body: &str| {
            CorePreferences::parse(&format!("[systems.S]\ncores = [\"x\"]\n[cores.x]\n{body}"))
        };
        assert!(parse("[cores.x.actions]\ntape_play = \"f13\"\n").is_ok());
        for bad in ["NOPE", "UNKNOWN", "RETROK_HOME", ""] {
            assert!(
                parse(&format!("[cores.x.actions]\ntape_play = \"{bad}\"\n")).is_err(),
                "{bad}"
            );
        }
        assert!(parse("[cores.x.actions]\nplay = \"HOME\"\n").is_err());
        assert!(parse("m3u_launch = \"other\"\n").is_err());
        assert!(parse("m3u_launch = \"program\"\n").is_err());
        assert!(parse("m3u_launch = \"program\"\nmedia = \"direct\"\n").is_err());
        assert!(parse("m3u_launch = \"program\"\nmedia = \"working_copy\"\n").is_ok());
        assert!(parse("m3u_launch = \"command\"\n").is_ok());
        assert!(parse("save_scope = \"all\"\n").is_err());
        assert!(parse("multi_disc = \"other\"\n").is_err());
        assert!(parse("multi_disc = \"disk_control\"\n").is_ok());
        assert!(parse("multi_disc = \"disk_control\"\nmedia = \"direct\"\n").is_ok());
        assert!(parse("multi_disc = \"disk_control\"\nmedia = \"working_copy\"\n").is_err());
        assert!(parse("multi_disc = \"playlist\"\nmedia = \"working_copy\"\n").is_ok());
        assert!(parse("[cores.x.options_by_extension]\ncpr = { k = \"v\" }\n").is_ok());
        for bad in [
            "CPR = { k = \"v\" }",
            "\".cpr\" = { k = \"v\" }",
            "cpr = { \"a b\" = \"v\" }",
            "cpr = { k = \"\" }",
            "cpr = { k = \" v\" }",
        ] {
            assert!(
                parse(&format!("[cores.x.options_by_extension]\n{bad}\n")).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn pad_devices_and_save_family_validation() {
        let parse = |t: &str| CorePreferences::parse(&format!("[systems]\n[cores.x]\n{t}"));
        let p = parse(
            "pad_devices = { digital = 1, dualshock = 517, default = \"dualshock\" }\n\
             save_family = \"psx-memcard\"\n",
        )
        .unwrap();
        let pad = p.pad_devices(&id("x")).unwrap();
        assert_eq!(pad.default, "dualshock");
        assert_eq!(pad.modes["digital"], 1);
        assert_eq!(pad.modes["dualshock"], 517);
        assert_eq!(p.save_family(&id("x")).as_deref(), Some("psx-memcard"));
        assert_eq!(p.save_family_cores("psx-memcard"), [id("x")]);
        assert!(p.save_family_cores("other").is_empty());
        assert!(p.pad_devices(&id("y")).is_none());
        assert!(p.save_family(&id("y")).is_none());
        for bad in [
            "pad_devices = { digital = 1, default = \"dualshock\" }",
            "pad_devices = { default = \"digital\" }",
            "pad_devices = { digital = 65536, default = \"digital\" }",
            "pad_devices = { digital = -1, default = \"digital\" }",
            "pad_devices = { analog = 3, digital = 1, default = \"digital\" }",
            "pad_devices = { digital = 1 }",
            "save_family = \"\"",
            "save_family = \"A/b\"",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse("pad_devices = { digital = 65535, default = \"digital\" }").is_ok());
    }

    /// Mirror of the runtime rules (`SaveGlob::new`): every shipped pattern must be usable at reset time.
    #[test]
    fn shipped_game_saves_fit_runtime_grammar() {
        let value: toml::Value = toml::from_str(BUILTIN).unwrap();
        let cores = value["cores"].as_table().unwrap();
        let mut seen = 0;
        for (id, core) in cores {
            let game_scope = core.get("save_scope").and_then(|v| v.as_str()) == Some("game");
            for p in core
                .get("game_saves")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .map(|p| p.as_str().unwrap())
            {
                seen += 1;
                let mut parts: Vec<&str> = p.split('/').collect();
                let file = parts.pop().unwrap();
                assert!(parts.len() <= 2, "{id}: {p}");
                assert!(
                    parts.iter().all(|d| !d.is_empty()
                        && d.bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')),
                    "{id}: {p}"
                );
                assert!(file.matches('*').count() <= 1, "{id}: {p}");
                assert!(
                    !file.is_empty() && !file.contains(['\\', ':', '\0']),
                    "{id}: {p}"
                );
                // `*.sav` without `{game}` is only valid for save_scope = "game" (no sub-folder).
                assert!(
                    file.contains("{game}") || (game_scope && parts.is_empty()),
                    "{id}: {p}"
                );
            }
        }
        assert!(seen > 0);
    }

    #[test]
    fn save_pattern_sub_folders() {
        for ok in [
            "{game}.brm",
            "opera/per_game/{game}.*.srm",
            "opera/{game}.srm",
            "a/b/{game}-*.sav",
        ] {
            assert!(is_save_pattern(ok), "{ok}");
        }
        for bad in [
            "a/b/*.sav",
            "A/{game}.srm",
            "a-b/{game}.srm",
            "a b/{game}.srm",
            "a/b/c/{game}.srm",
            "/abs/{game}.srm",
            "../{game}.srm",
            "a/../{game}.srm",
            "a//{game}.srm",
            "a/",
            "a/*",
            "*/x.srm",
            "{game}/x.srm",
            "a\\b/{game}.srm",
            "C:/x.srm",
            "a/b/{game}.*.*",
            "./{game}.srm",
        ] {
            assert!(!is_save_pattern(bad), "{bad}");
        }
    }

    #[test]
    fn builtin_ps1_and_3do_data() {
        let prefs = CorePreferences::builtin();
        let psx = "Sony - PlayStation";
        let ids = ["pcsx_rearmed", "swanstation", "mednafen_psx"];
        assert_eq!(
            prefs.for_system(psx),
            ids.iter().map(|c| id(c)).collect::<Vec<_>>()
        );
        assert_eq!(prefs.for_system("The 3DO Company - 3DO"), [id("opera")]);
        assert_eq!(prefs.save_family_cores("psx-memcard"), {
            let mut v: Vec<_> = ids.iter().map(|c| id(c)).collect();
            v.sort();
            v
        });
        // « Réinitialiser les sauvegardes » must reach the memory card of every PS1 core.
        for c in ids {
            assert!(
                prefs
                    .game_save_patterns(&id(c))
                    .contains(&"{game}.srm".to_owned()),
                "{c}"
            );
        }
        for c in ids {
            let c = id(c);
            let req = prefs.required_firmware(&c, psx).unwrap();
            assert_eq!(req.fallback, Some(FirmwareFallback::Core), "{c}");
            assert_eq!(req.files["japan"], "scph5500.bin");
            assert_eq!(req.files["usa"], "scph5501.bin");
            assert_eq!(req.files["europe"], "scph5502.bin");
            assert_eq!(req.default, "usa");
            let pad = prefs.pad_devices(&c).unwrap();
            assert_eq!(pad.default, "digital");
            assert_eq!(pad.modes["digital"], 1);
            assert!(prefs.builtin_firmware(&c).is_some());
        }
        assert_eq!(
            prefs.pad_devices(&id("swanstation")).unwrap().modes["dualshock"],
            261
        );
        assert_eq!(
            prefs.pad_devices(&id("pcsx_rearmed")).unwrap().modes["dualshock"],
            517
        );
        assert_eq!(
            prefs.pad_devices(&id("mednafen_psx")).unwrap().modes["dualshock"],
            517
        );
        assert!(
            prefs
                .frontend_options(&id("swanstation"))
                .contains(&("swanstation_GPU_Renderer".to_owned(), "Software".to_owned()))
        );
        let opera = id("opera");
        let req = prefs
            .required_firmware(&opera, "The 3DO Company - 3DO")
            .unwrap();
        assert_eq!(req.files["usa"], "panafz10.bin");
        assert_eq!(
            req.fallback,
            Some(FirmwareFallback::Option {
                option: "opera_bios".to_owned(),
                value: "opera-boot-internal".to_owned()
            })
        );
        assert!(prefs.pad_devices(&opera).is_none());
        assert!(prefs.save_family(&opera).is_none());
        assert!(
            prefs
                .game_save_patterns(&opera)
                .contains(&"opera/per_game/{game}.*.srm".to_owned())
        );
    }

    #[test]
    fn multi_disc_builtin() {
        let prefs = CorePreferences::builtin();
        for core in ["genesis_plus_gx", "picodrive"] {
            assert_eq!(
                prefs.multi_disc(&id(core)),
                MultiDiscPref::DiskControl,
                "{core}"
            );
        }
        for core in [
            "pcsx_rearmed",
            "swanstation",
            "mednafen_psx",
            "opera",
            "puae",
            "cap32",
            "unknown",
        ] {
            assert_eq!(
                prefs.multi_disc(&id(core)),
                MultiDiscPref::Playlist,
                "{core}"
            );
        }
    }
}
