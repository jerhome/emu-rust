//! The only filter of the « add a system » view (ADR 0025 §8, §9): what a `.info` allows.

use emu_assets::cores::{CoreInfo, CorePreferences, RenderNeed};
use emu_library::{MachineTier, arcade_source, cartridge_extensions, disc_extensions, known_tier};

/// Verdict for one core of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Addability {
    /// Can be added; `warnings` are shown on the sheet.
    Ok { warnings: Vec<AddWarning> },
    /// Needs hardware rendering: greyed « prévu en 9.0 ».
    HardwareRender,
    /// Only disc formats emu-rust does not read: greyed.
    NoDiscFormat,
    /// Not proposed (no usable extension, not an emulator…).
    NotProposed,
}

/// Warning of the sheet of a core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AddWarning {
    Experimental,
    /// The core wants the keyboard (`needs_kbd_mouse_focus`): keyboard systems come in 8.6.
    KeyboardNeeded,
    /// `savestate = false` in the `.info`.
    NoSavestates,
    /// Core absent from `cores.toml`: « contenu non vérifié ».
    UnverifiedContent,
    /// An arcade core whose list of games emu-rust does not read.
    NoFileCheck,
}

/// Extensions that name a container, not a format: they never make a system on their own.
const CONTAINER_EXTENSIONS: [&str; 4] = ["zip", "7z", "m3u", "m3u8"];

/// What one machine of a core can be, from the extensions the core reads and the tier of the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Support {
    Cartridge,
    Disc,
    NoDiscFormat,
    Arcade,
    NotProposed,
}

/// `emulator`: the `.info` says so; an archive-only core that is not one is a game engine.
pub(super) fn support(extensions: &[String], database: Option<&str>, emulator: bool) -> Support {
    let tier = database.and_then(known_tier);
    let lower: Vec<String> = extensions.iter().map(|e| e.to_ascii_lowercase()).collect();
    let only_archives = !lower.is_empty() && lower.iter().all(|e| e == "zip" || e == "7z");
    if only_archives {
        return if emulator {
            Support::Arcade
        } else {
            Support::NotProposed
        };
    }
    if tier == Some(MachineTier::Arcade) && lower.iter().any(|e| e == "zip") {
        return Support::Arcade;
    }
    let cartridge = !cartridge_extensions(&lower).is_empty();
    let disc = match tier {
        Some(MachineTier::Disc) => !disc_extensions(&lower).is_empty(),
        // A machine nothing is known of has CDs when the core reads nothing else than them, `cue` included.
        None => !cartridge && lower.iter().any(|e| e == "cue"),
        _ => false,
    };
    if disc {
        Support::Disc
    } else if cartridge && tier != Some(MachineTier::Disc) {
        Support::Cartridge
    } else if lower.iter().any(|e| is_format(e)) {
        Support::NoDiscFormat
    } else {
        Support::NotProposed
    }
}

/// The extensions of a definition of this machine; empty when it cannot be written.
pub(super) fn machine_extensions(extensions: &[String], database: Option<&str>) -> Vec<String> {
    // Only a machine already found addable gets here: whether the core is an emulator has been answered.
    const EMULATOR: bool = true;
    match support(extensions, database, EMULATOR) {
        Support::Cartridge => cartridge_extensions(extensions),
        Support::Disc => disc_extensions(extensions),
        _ => Vec::new(),
    }
}

pub(super) fn is_emulator(info: &CoreInfo) -> bool {
    info.categories
        .iter()
        .any(|c| c.eq_ignore_ascii_case("emulator"))
}

fn is_format(extension: &str) -> bool {
    !CONTAINER_EXTENSIONS.contains(&extension)
        && (1..=8).contains(&extension.len())
        && extension.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `CoreInfo` + the rules of `emu-library` (extensions, tiers). Never reports [`AddWarning::UnverifiedContent`]:
/// that one depends on `cores.toml`, see [`addability_with`].
pub fn addability(info: &CoreInfo) -> Addability {
    let databases: Vec<Option<&str>> = if info.databases.is_empty() {
        vec![None]
    } else {
        info.databases.iter().map(|d| Some(d.as_str())).collect()
    };
    let emulator = is_emulator(info);
    let supports: Vec<Support> = databases
        .iter()
        .map(|d| support(&info.extensions, *d, emulator))
        .collect();
    verdict(info, &supports)
}

/// The verdict of a core for these machines of it: addable when one of them is.
pub(super) fn verdict(info: &CoreInfo, supports: &[Support]) -> Addability {
    if matches!(info.render, RenderNeed::Hardware(_)) {
        return Addability::HardwareRender;
    }
    if !supports
        .iter()
        .any(|s| matches!(s, Support::Cartridge | Support::Disc | Support::Arcade))
    {
        return if supports.contains(&Support::NoDiscFormat) {
            Addability::NoDiscFormat
        } else {
            Addability::NotProposed
        };
    }
    let mut warnings = Vec::new();
    if info.experimental {
        warnings.push(AddWarning::Experimental);
    }
    let computer = info
        .databases
        .iter()
        .any(|d| known_tier(d) == Some(MachineTier::Computer));
    if info.keyboard_focus == Some(true) || computer {
        warnings.push(AddWarning::KeyboardNeeded);
    }
    if info.savestate == Some(false) {
        warnings.push(AddWarning::NoSavestates);
    }
    if supports.contains(&Support::Arcade) && arcade_source(info.id.as_str()).is_none() {
        warnings.push(AddWarning::NoFileCheck);
    }
    Addability::Ok { warnings }
}

/// [`addability`] plus the « unverified content » warning of a core `prefs` has not examined.
pub fn addability_with(info: &CoreInfo, prefs: &CorePreferences) -> Addability {
    with_prefs(addability(info), info, prefs)
}

pub(super) fn with_prefs(
    verdict: Addability,
    info: &CoreInfo,
    prefs: &CorePreferences,
) -> Addability {
    match verdict {
        Addability::Ok { mut warnings } => {
            if !prefs.is_examined(&info.id) {
                warnings.push(AddWarning::UnverifiedContent);
            }
            Addability::Ok { warnings }
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use emu_assets::cores::{CoreId, HwApi, HwApiKind};

    use super::*;

    fn info(extensions: &[&str], databases: &[&str]) -> CoreInfo {
        CoreInfo {
            id: CoreId::new("some_core").unwrap(),
            display_name: "Some core".to_owned(),
            core_name: None,
            version: None,
            license: None,
            extensions: extensions.iter().map(|s| (*s).to_owned()).collect(),
            databases: databases.iter().map(|s| (*s).to_owned()).collect(),
            firmware: Vec::new(),
            description: None,
            system_name: None,
            categories: vec!["Emulator".to_owned()],
            experimental: false,
            render: RenderNeed::Software,
            supports_no_game: None,
            needs_fullpath: None,
            keyboard_focus: None,
            savestate: None,
            disk_control: None,
        }
    }

    #[test]
    fn a_cartridge_core_is_addable_without_warning() {
        assert_eq!(
            addability(&info(&["a26", "bin"], &["Atari - 2600"])),
            Addability::Ok {
                warnings: Vec::new()
            }
        );
    }

    #[test]
    fn hardware_rendering_is_refused_for_the_ninth_version() {
        let mut core = info(&["a26"], &["Atari - 2600"]);
        core.render = RenderNeed::Hardware(vec![HwApi {
            kind: HwApiKind::OpenGlCore,
            min_version: Some((3, 3)),
        }]);
        assert_eq!(addability(&core), Addability::HardwareRender);
    }

    #[test]
    fn an_unknown_render_need_is_not_a_refusal() {
        let mut core = info(&["a26"], &[]);
        core.render = RenderNeed::Unknown;
        assert!(matches!(addability(&core), Addability::Ok { .. }));
    }

    #[test]
    fn a_disc_machine_is_addable_when_the_core_reads_cue_chd_or_iso() {
        assert_eq!(
            addability(&info(&["cue", "chd", "m3u"], &["Sony - PlayStation"])),
            Addability::Ok {
                warnings: Vec::new()
            }
        );
    }

    #[test]
    fn an_archive_only_emulator_is_arcade() {
        assert!(matches!(
            addability(&info(&["zip", "7z"], &["Some - Unknown Games"])),
            Addability::Ok { .. }
        ));
        let mut game = info(&["zip"], &[]);
        game.categories = vec!["Game".to_owned()];
        assert_eq!(addability(&game), Addability::NotProposed);
    }

    #[test]
    fn no_extension_is_not_proposed() {
        assert_eq!(addability(&info(&[], &[])), Addability::NotProposed);
        assert_eq!(addability(&info(&["m3u"], &[])), Addability::NotProposed);
    }

    #[test]
    fn warnings_follow_the_info_flags() {
        let mut core = info(&["xyz"], &[]);
        core.experimental = true;
        core.keyboard_focus = Some(true);
        core.savestate = Some(false);
        assert_eq!(
            addability(&core),
            Addability::Ok {
                warnings: vec![
                    AddWarning::Experimental,
                    AddWarning::KeyboardNeeded,
                    AddWarning::NoSavestates
                ]
            }
        );
    }

    #[test]
    fn a_core_outside_cores_toml_carries_the_unverified_warning() {
        let core = info(&["xyz"], &[]);
        let verdict = addability_with(&core, &CorePreferences::builtin());
        assert_eq!(
            verdict,
            Addability::Ok {
                warnings: vec![AddWarning::UnverifiedContent]
            }
        );
        let known = CorePreferences::builtin();
        let examined = known.systems().flat_map(|(_, c)| c.iter()).next().unwrap();
        let mut core = info(&["xyz"], &[]);
        core.id = examined.clone();
        assert_eq!(
            addability_with(&core, &known),
            Addability::Ok {
                warnings: Vec::new()
            }
        );
    }
}
