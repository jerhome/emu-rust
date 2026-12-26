//! The machines a core offers, the rows of the « add » view, and the definitions written from a `.info` and a
//! probe (ADR 0025 §4, §9). Pure: no I/O, no catalog publication.

use std::collections::BTreeMap;

use emu_assets::cores::{CoreId, CoreInfo, CorePreferences};
use emu_library::{Catalog, CustomSystemDraft, DefinitionOrigin, normalize_name, proposed_id};
use emu_runtime::DryRunReport;

use super::Addability;
use super::addability::{Support, machine_extensions, support, verdict, with_prefs};

/// What can be done with one machine (one `database` name) of a core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MachineState {
    Available,
    /// A definition already exists.
    AlreadyAdded,
    /// The core reads none of the CD formats emu-rust reads.
    NoDiscFormat,
    /// An arcade machine: « prévu en 8.5 ».
    ArcadePlanned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Machine {
    /// libretro database name; `None` for the 31 cores that name none (one machine, from the core's name).
    pub database: Option<String>,
    pub name: String,
    pub state: MachineState,
}

/// One core of the list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AddRow {
    pub core: CoreId,
    pub name: String,
    pub verdict: Addability,
    pub machines: Vec<Machine>,
    pub license: Option<String>,
}

/// The machines of `info` that no official system plays, in the order of the `.info`.
fn machines_of(info: &CoreInfo, catalog: &Catalog) -> Vec<Machine> {
    if info.databases.is_empty() {
        let raw = info.system_name.as_deref().unwrap_or(&info.display_name);
        let added = catalog.customs().any(|c| {
            c.origin.core == info.id.as_str()
                && catalog
                    .system(&c.id)
                    .is_some_and(|s| s.libretro_name().is_none())
        });
        return vec![Machine {
            database: None,
            name: normalize_name(raw),
            state: if added {
                MachineState::AlreadyAdded
            } else {
                MachineState::Available
            },
        }];
    }
    let has_database = |database: &str, custom: bool| {
        catalog
            .systems()
            .iter()
            .chain(catalog.masked_official())
            .any(|s| s.is_custom() == custom && s.libretro_name() == Some(database))
    };
    info.databases
        .iter()
        // A machine an official system plays is not offered at all.
        .filter(|database| !has_database(database, false))
        .map(|database| {
            let state = if has_database(database, true) {
                MachineState::AlreadyAdded
            } else {
                match support(&info.extensions, Some(database)) {
                    Support::Cartridge | Support::Disc => MachineState::Available,
                    Support::Arcade => MachineState::ArcadePlanned,
                    Support::NoDiscFormat | Support::NotProposed => MachineState::NoDiscFormat,
                }
            };
            Machine {
                database: Some(database.clone()),
                name: normalize_name(database),
                state,
            }
        })
        .collect()
}

fn is_emulator(info: &CoreInfo) -> bool {
    info.categories
        .iter()
        .any(|c| c.eq_ignore_ascii_case("emulator"))
}

/// The rows of the « add » view. `downloadable` tells whether the buildbot offers the core on this platform (or it
/// is installed). Default view: emulators that are not experimental; `show_all`: every core that `addability`
/// accepts, and for a non-emulator nothing greyed. A core with no machine left to show is left out.
/// Every word of `search` must be found, ignoring case and in any order, in the core, the shown machines or, when
/// none is hidden, the system name.
pub(crate) fn add_rows(
    infos: &BTreeMap<CoreId, CoreInfo>,
    downloadable: &dyn Fn(&CoreId) -> bool,
    catalog: &Catalog,
    prefs: &CorePreferences,
    show_all: bool,
    search: &str,
) -> Vec<AddRow> {
    let search = search.to_lowercase();
    let words: Vec<&str> = search.split_whitespace().collect();
    let mut rows: Vec<AddRow> = infos
        .values()
        .filter(|info| downloadable(&info.id))
        .filter_map(|info| {
            let machines = machines_of(info, catalog);
            if machines.is_empty() {
                return None;
            }
            // Only the machines on the row count: a supported one must not make the core look addable.
            let databases: Vec<Option<&str>> =
                machines.iter().map(|m| m.database.as_deref()).collect();
            let verdict = with_prefs(verdict(info, &databases), info, prefs);
            if verdict == Addability::NotProposed {
                return None;
            }
            let wanted = if show_all {
                is_emulator(info) || matches!(verdict, Addability::Ok { .. })
            } else {
                is_emulator(info) && !info.experimental
            };
            if !wanted {
                return None;
            }
            let matches = words.is_empty() || {
                let mut texts = vec![info.display_name.as_str(), info.id.as_str()];
                // The system name may name a hidden machine: searched only when none is.
                if machines.len() >= info.databases.len() {
                    texts.extend(info.system_name.as_deref());
                }
                texts.extend(machines.iter().map(|m| m.name.as_str()));
                let texts: Vec<String> = texts.iter().map(|t| t.to_lowercase()).collect();
                words.iter().all(|w| texts.iter().any(|t| t.contains(w)))
            };
            matches.then(|| AddRow {
                core: info.id.clone(),
                name: info.display_name.clone(),
                verdict,
                machines,
                license: info.license.clone(),
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.core.cmp(&b.core))
    });
    rows
}

/// What the core reads: the probe's list when it gave one (it replaces the `.info`, ADR 0025 §4), else the
/// `.info`'s.
fn read_extensions<'a>(info: &'a CoreInfo, report: Option<&'a DryRunReport>) -> &'a [String] {
    match report {
        Some(r) if !r.extensions.is_empty() => &r.extensions,
        _ => &info.extensions,
    }
}

/// The definitions of the chosen machines, and the names of those the core leaves without any extension.
#[derive(Debug, Default)]
pub(crate) struct Drafted {
    pub drafts: Vec<CustomSystemDraft>,
    pub left_out: Vec<String>,
}

/// One definition per chosen machine, with the extensions of its kind (cartridges or CDs); the ids come from `proposed_id` against the systems of `catalog` and the
/// ids of the same batch. `now_unix` and `created_by` fill the origin.
pub(crate) fn drafts_for(
    info: &CoreInfo,
    chosen: &[Machine],
    report: Option<&DryRunReport>,
    catalog: &Catalog,
    now_unix: u64,
    created_by: &str,
) -> Drafted {
    let raw = read_extensions(info, report);
    let mut ids: Vec<String> = Vec::new();
    let mut drafted = Drafted::default();
    for machine in chosen {
        let extensions = machine_extensions(raw, machine.database.as_deref());
        if extensions.is_empty() {
            drafted.left_out.push(machine.name.clone());
            continue;
        }
        let taken = |id: &str| catalog.system(id).is_some() || ids.iter().any(|i| i == id);
        let id = proposed_id(machine.database.as_deref(), &machine.name, &taken);
        ids.push(id.clone());
        drafted.drafts.push(CustomSystemDraft {
            id,
            name: machine.name.clone(),
            database: machine.database.clone(),
            extensions,
            dats: Vec::new(),
            screenscraper: None,
            igdb: None,
            cores: vec![info.id.to_string()],
            ignored_firmware: Vec::new(),
            origin: DefinitionOrigin {
                core: info.id.to_string(),
                info_name: info.system_name.clone(),
                created_by: created_by.to_owned(),
                created_unix: now_unix,
            },
        });
    }
    drafted
}

#[cfg(test)]
mod tests {
    use emu_assets::cores::{HwApi, HwApiKind, RenderNeed};

    use super::*;

    fn info(id: &str, extensions: &[&str], databases: &[&str]) -> CoreInfo {
        CoreInfo {
            id: CoreId::new(id).unwrap(),
            display_name: format!("Machine ({id})"),
            core_name: None,
            version: None,
            license: Some("MIT".to_owned()),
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

    fn report(extensions: &[&str]) -> DryRunReport {
        DryRunReport {
            outcome: emu_runtime::DryRunOutcome::Probed,
            frames_run: 0,
            library_name: String::new(),
            library_version: String::new(),
            extensions: extensions.iter().map(|s| (*s).to_owned()).collect(),
            need_fullpath: false,
            supports_no_game: false,
            hw_render: None,
            descriptors: Vec::new(),
        }
    }

    fn rows_of(list: Vec<CoreInfo>, show_all: bool, search: &str) -> Vec<AddRow> {
        let infos: BTreeMap<CoreId, CoreInfo> =
            list.into_iter().map(|i| (i.id.clone(), i)).collect();
        add_rows(
            &infos,
            &|_| true,
            &Catalog::official(),
            &CorePreferences::builtin(),
            show_all,
            search,
        )
    }

    #[test]
    fn a_core_of_an_official_machine_is_not_offered() {
        let rows = rows_of(
            vec![
                info(
                    "snes9x_like",
                    &["sfc"],
                    &["Nintendo - Super Nintendo Entertainment System"],
                ),
                info("stella_like", &["a26", "bin"], &["Atari - 2600"]),
            ],
            false,
            "",
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].core.as_str(), "stella_like");
        assert_eq!(rows[0].machines[0].state, MachineState::Available);
    }

    #[test]
    fn a_supported_machine_is_hidden_and_the_others_of_its_core_stay() {
        let rows = rows_of(
            vec![info(
                "snes9x_like",
                &["sfc"],
                &[
                    "Nintendo - Super Nintendo Entertainment System",
                    "Nintendo - Sufami Turbo",
                    "Nintendo - Satellaview",
                ],
            )],
            false,
            "",
        );
        let names: Vec<&str> = rows[0].machines.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Nintendo - Sufami Turbo", "Nintendo - Satellaview"]);
    }

    #[test]
    fn search_ignores_a_hidden_machine_and_the_system_name_that_goes_with_it() {
        let mut mixed = info(
            "snes9x_like",
            &["sfc"],
            &[
                "Nintendo - Super Nintendo Entertainment System",
                "Nintendo - Sufami Turbo",
            ],
        );
        mixed.display_name = "Nintendo - SNES (Snes9x)".to_owned();
        mixed.system_name = Some("Super Nintendo Entertainment System".to_owned());
        let mut whole = info("other_core", &["xyz"], &["Other - Thing"]);
        whole.system_name = Some("Gadget Deluxe".to_owned());
        let list = vec![mixed, whole];
        let ids = |search: &str| -> Vec<String> {
            rows_of(list.clone(), false, search)
                .iter()
                .map(|r| r.core.to_string())
                .collect()
        };
        assert!(ids("Super Nintendo").is_empty());
        assert_eq!(ids("sufami"), ["snes9x_like"]);
        assert_eq!(ids("SNES"), ["snes9x_like"]);
        assert_eq!(ids("gadget"), ["other_core"]);
    }

    #[test]
    fn search_looks_for_every_typed_word_in_any_order() {
        // The shape of `puae2021_libretro.info`: one machine is official, so hidden with the system name.
        let mut amiga = info(
            "puae2021",
            &["adf", "cue"],
            &["Commodore - Amiga", "Commodore - CD32", "Commodore - CDTV"],
        );
        amiga.display_name = "Commodore - Amiga (PUAE 2021)".to_owned();
        amiga.system_name = Some("Amiga".to_owned());
        let found = |search: &str| !rows_of(vec![amiga.clone()], false, search).is_empty();
        assert!(found("Amiga CD32"));
        assert!(found("  cd32   AMIGA "));
        assert!(!found("Amiga CD32 Jaguar"));
    }

    #[test]
    fn experimental_cores_and_non_emulators_need_show_all() {
        let mut experimental = info("exp_core", &["xyz"], &[]);
        experimental.experimental = true;
        let mut game = info("game_core", &["xyz"], &[]);
        game.categories = vec!["Game".to_owned()];
        let list = vec![experimental, game, info("plain_core", &["xyz"], &[])];
        let ids = |rows: Vec<AddRow>| -> Vec<String> {
            rows.iter().map(|r| r.core.to_string()).collect()
        };
        assert_eq!(ids(rows_of(list.clone(), false, "")), ["plain_core"]);
        assert_eq!(
            ids(rows_of(list, true, "")),
            ["exp_core", "game_core", "plain_core"]
        );
    }

    #[test]
    fn greyed_cores_keep_their_tier_and_a_non_emulator_is_never_greyed() {
        let mut hardware = info("hw_core", &["a26"], &["Atari - 2600"]);
        hardware.render = RenderNeed::Hardware(vec![HwApi {
            kind: HwApiKind::OpenGlCore,
            min_version: None,
        }]);
        let disc = info("cd_core", &["ccd", "toc"], &["Some - Fictional CD"]);
        let mut engine = info("engine_core", &["ccd"], &[]);
        engine.categories = vec!["Game".to_owned()];
        let rows = rows_of(vec![hardware, disc, engine], true, "");
        let verdicts: Vec<(String, Addability)> = rows
            .iter()
            .map(|r| (r.core.to_string(), r.verdict.clone()))
            .collect();
        assert_eq!(
            verdicts,
            [
                ("cd_core".to_owned(), Addability::NoDiscFormat),
                ("hw_core".to_owned(), Addability::HardwareRender),
            ]
        );
    }

    #[test]
    fn a_cartridge_and_a_cd_machine_of_one_core_get_their_own_extensions() {
        let core = info(
            "pce_like",
            &["pce", "cue", "ccd", "chd", "m3u"],
            &[
                "NEC - PC Engine - TurboGrafx 16",
                "NEC - PC Engine CD - TurboGrafx-CD",
            ],
        );
        let rows = rows_of(vec![core.clone()], false, "");
        let states: Vec<MachineState> = rows[0].machines.iter().map(|m| m.state).collect();
        assert_eq!(states, [MachineState::Available, MachineState::Available]);
        let drafted = drafts_for(
            &core,
            &rows[0].machines,
            None,
            &Catalog::official(),
            1_764_028_800,
            "emu-rust 8.4.0",
        );
        let written: Vec<(&str, Vec<String>)> = drafted
            .drafts
            .iter()
            .map(|d| (d.id.as_str(), d.extensions.clone()))
            .collect();
        assert_eq!(
            written,
            [
                ("pcengine", vec!["pce".to_owned()]),
                ("pcenginecd", vec!["cue".to_owned(), "chd".to_owned()]),
            ]
        );
        assert!(drafted.left_out.is_empty());
        // Ticked together, they make two definitions on the disk.
        let tmp = tempfile::tempdir().unwrap();
        for draft in &drafted.drafts {
            let catalog = Catalog::load(tmp.path()).catalog;
            emu_library::write_custom(tmp.path(), draft, &catalog).unwrap();
        }
        assert!(tmp.path().join("pcengine.toml").is_file());
        assert!(tmp.path().join("pcenginecd.toml").is_file());
    }

    #[test]
    fn an_arcade_machine_does_not_block_the_cd_machine_of_its_core() {
        let rows = rows_of(
            vec![info(
                "cdi_like",
                &["zip", "chd", "cue", "iso"],
                &["MAME", "Philips - CD-i"],
            )],
            false,
            "",
        );
        assert!(matches!(rows[0].verdict, Addability::Ok { .. }));
        let states: Vec<MachineState> = rows[0].machines.iter().map(|m| m.state).collect();
        assert_eq!(
            states,
            [MachineState::ArcadePlanned, MachineState::Available]
        );
    }

    #[test]
    fn a_machine_the_probed_core_leaves_without_extension_is_not_written() {
        let core = info(
            "pce_like",
            &["pce", "cue"],
            &[
                "NEC - PC Engine - TurboGrafx 16",
                "NEC - PC Engine CD - TurboGrafx-CD",
            ],
        );
        let machines = machines_of(&core, &Catalog::official());
        let drafted = drafts_for(
            &core,
            &machines,
            Some(&report(&["cue"])),
            &Catalog::official(),
            1,
            "t",
        );
        assert_eq!(drafted.drafts.len(), 1);
        assert_eq!(drafted.drafts[0].id, "pcenginecd");
        assert_eq!(drafted.left_out, ["NEC - PC Engine - TurboGrafx 16"]);
    }

    #[test]
    fn search_matches_the_machine_and_ignores_case() {
        let list = vec![
            info("a_core", &["xyz"], &["Acme - Fictional Console"]),
            info("b_core", &["xyz"], &["Other - Thing"]),
        ];
        let rows = rows_of(list, false, " FICTIONAL ");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].core.as_str(), "a_core");
    }

    #[test]
    fn a_core_without_database_is_one_machine_named_after_it() {
        let mut core = info("odd_core", &["odd"], &[]);
        core.system_name = Some("Odd / Machine".to_owned());
        let rows = rows_of(vec![core], false, "");
        assert_eq!(rows[0].machines.len(), 1);
        assert_eq!(rows[0].machines[0].database, None);
        assert_eq!(rows[0].machines[0].name, "Odd - Machine");
    }

    #[test]
    fn drafts_take_the_probe_extensions_and_distinct_ids() {
        let core = info(
            "fic_core",
            &["old"],
            &["Acme - Fictional Console", "Acme - Fictional Console 2"],
        );
        let machines: Vec<Machine> = machines_of(&core, &Catalog::official());
        let report = report(&["NEW", "zip", "cue"]);
        let drafts = drafts_for(
            &core,
            &machines,
            Some(&report),
            &Catalog::official(),
            1_764_028_800,
            "emu-rust 8.0.0",
        )
        .drafts;
        assert_eq!(drafts.len(), 2);
        assert_ne!(drafts[0].id, drafts[1].id);
        assert!(drafts.iter().all(|d| d.extensions == ["new"]));
        assert_eq!(drafts[0].cores, ["fic_core"]);
        assert_eq!(drafts[0].origin.core, "fic_core");
        assert!(drafts[0].dats.is_empty());
        // Both drafts pass the validation the library applies when they are written.
        for d in &drafts {
            emu_library::validate_custom(d, &Catalog::official(), true).unwrap();
        }
    }

    #[test]
    fn without_a_probe_the_info_extensions_are_used() {
        let core = info("fic_core", &["abc", "m3u"], &["Acme - Fictional Console"]);
        assert_eq!(read_extensions(&core, None), ["abc", "m3u"]);
        assert_eq!(read_extensions(&core, Some(&report(&[]))), ["abc", "m3u"]);
        assert_eq!(machine_extensions(&core.extensions, None), ["abc"]);
    }
}
