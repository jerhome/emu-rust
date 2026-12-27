//! The only filter of the « add a system » view (ADR 0025 §8, §9): what a `.info` allows.

use emu_assets::cores::{AddedCoreFacts, CoreInfo, CorePreferences, RenderNeed};
use emu_library::{
    MachineTier, arcade_source, cartridge_extensions, computer_extensions, disc_extensions,
    known_tier,
};
use emu_runtime::DryRunReport;

/// Verdict for one core of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Addability {
    /// Can be added; `warnings` are shown on the sheet.
    Ok { warnings: Vec<AddWarning> },
    /// Needs hardware rendering: greyed « prévu en 11.0 ».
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
    let computer = tier == Some(MachineTier::Computer);
    let cartridge = !media_extensions(&lower, computer).is_empty();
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

/// The extensions of a machine without CD: a computer also takes the images of hard disks (`img`).
fn media_extensions(extensions: &[String], computer: bool) -> Vec<String> {
    if computer {
        computer_extensions(extensions)
    } else {
        cartridge_extensions(extensions)
    }
}

/// The extensions of a definition of this machine; empty when it cannot be written.
pub(super) fn machine_extensions(
    extensions: &[String],
    database: Option<&str>,
    computer: bool,
) -> Vec<String> {
    // Only a machine already found addable gets here: whether the core is an emulator has been answered.
    const EMULATOR: bool = true;
    match support(extensions, database, EMULATOR) {
        Support::Cartridge => media_extensions(extensions, computer),
        Support::Disc => disc_extensions(extensions),
        _ => Vec::new(),
    }
}

/// What the box « this is a computer » starts as (design v8.6 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProposedNature {
    Computer,
    Console,
    /// No source answers: the user is asked.
    Ask,
}

/// The first source that answers: the shipped facts of the core, the table of the machines, the core itself at the
/// probe, its `.info`. A « no » of the core or of the `.info` proves nothing. A game engine is never a computer, and
/// the caller shows no box for it.
pub(crate) fn proposed_nature(
    facts: Option<&AddedCoreFacts>,
    database: Option<&str>,
    probe: Option<&DryRunReport>,
    info: &CoreInfo,
) -> ProposedNature {
    let of = |computer| {
        if computer {
            ProposedNature::Computer
        } else {
            ProposedNature::Console
        }
    };
    if info.is_game_engine() {
        return ProposedNature::Console;
    }
    if let Some(computer) = facts.and_then(|f| f.computer) {
        return of(computer);
    }
    match database.and_then(known_tier) {
        Some(MachineTier::Computer) => return ProposedNature::Computer,
        Some(MachineTier::Cartridge) => return ProposedNature::Console,
        _ => {}
    }
    if probe.is_some_and(|p| p.keyboard) || info.keyboard_focus == Some(true) {
        ProposedNature::Computer
    } else {
        ProposedNature::Ask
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
    addability_of(info, info.databases.iter().map(String::as_str).collect())
}

fn addability_of(info: &CoreInfo, databases: Vec<&str>) -> Addability {
    let databases: Vec<Option<&str>> = if databases.is_empty() {
        vec![None]
    } else {
        databases.into_iter().map(Some).collect()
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
    if info.savestate == Some(false) {
        warnings.push(AddWarning::NoSavestates);
    }
    if supports.contains(&Support::Arcade) && arcade_source(info.id.as_str()).is_none() {
        warnings.push(AddWarning::NoFileCheck);
    }
    Addability::Ok { warnings }
}

/// [`addability`] for the machines `prefs` offers, plus the « unverified content » warning of a core it has not examined.
pub fn addability_with(info: &CoreInfo, prefs: &CorePreferences) -> Addability {
    let databases = super::machine::databases(info, prefs);
    with_prefs(addability_of(info, databases), info, prefs)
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
        core.savestate = Some(false);
        assert_eq!(
            addability(&core),
            Addability::Ok {
                warnings: vec![AddWarning::Experimental, AddWarning::NoSavestates]
            }
        );
    }

    fn report(keyboard: bool) -> DryRunReport {
        DryRunReport {
            outcome: emu_runtime::DryRunOutcome::Probed,
            frames_run: 0,
            library_name: String::new(),
            library_version: String::new(),
            extensions: Vec::new(),
            need_fullpath: false,
            supports_no_game: false,
            hw_render: None,
            descriptors: Vec::new(),
            keyboard,
        }
    }

    #[test]
    fn the_first_source_that_answers_ticks_the_box() {
        use ProposedNature::{Ask, Computer, Console};
        const SPECTRUM: Option<&str> = Some("Sinclair - ZX Spectrum");
        const ATARI: Option<&str> = Some("Atari - 2600");
        let facts = |computer| AddedCoreFacts {
            computer: Some(computer),
        };
        let plain = info(&["xyz"], &[]);
        let mut focused = plain.clone();
        focused.keyboard_focus = Some(true);
        let keyboard = report(true);
        let silent = report(false);
        let nature = proposed_nature;
        // The shipped facts come before everything, the table before the core and the .info.
        assert_eq!(nature(Some(&facts(true)), ATARI, None, &plain), Computer);
        assert_eq!(nature(Some(&facts(false)), SPECTRUM, None, &plain), Console);
        assert_eq!(nature(None, SPECTRUM, Some(&silent), &plain), Computer);
        assert_eq!(nature(None, ATARI, Some(&keyboard), &focused), Console);
        assert_eq!(nature(None, None, Some(&keyboard), &plain), Computer);
        assert_eq!(nature(None, None, Some(&silent), &focused), Computer);
        assert_eq!(nature(None, None, Some(&silent), &plain), Ask);
        assert_eq!(nature(None, Some("Acme - Unknown"), None, &plain), Ask);
        // Nothing is known of an added core that only has other facts.
        let nothing = AddedCoreFacts::default();
        assert_eq!(nature(Some(&nothing), None, None, &plain), Ask);
        // The one shipped fact: the Macintosh, absent from the table.
        let builtin = CorePreferences::builtin();
        let mac = CoreId::new("minivmac").unwrap();
        assert_eq!(
            nature(builtin.added_core(&mac), None, None, &plain),
            Computer
        );
        let mut engine = focused;
        engine.categories = vec!["Game engine".to_owned()];
        assert_eq!(nature(None, SPECTRUM, Some(&keyboard), &engine), Console);
    }

    #[test]
    fn a_computer_keeps_the_images_of_hard_disks() {
        let read: Vec<String> = ["dsk", "img", "zip", "m3u"].map(str::to_owned).to_vec();
        assert_eq!(machine_extensions(&read, None, true), ["dsk", "img"]);
        assert_eq!(machine_extensions(&read, None, false), ["dsk"]);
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
