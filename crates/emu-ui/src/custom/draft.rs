//! The machines a core offers, the rows of the « add » view, and the definitions written from a `.info` and a
//! probe (ADR 0025 §4, §9). Pure: no I/O, no catalog publication.

use std::collections::BTreeMap;

use emu_assets::cores::{CoreId, CoreInfo, CorePreferences};
use emu_library::{
    ARCADE_ID, Catalog, CustomSystemDraft, DefinitionOrigin, MachineTier, arcade_cores, known_tier,
    normalize_name, proposed_id,
};
use emu_runtime::DryRunReport;

use super::Addability;
use super::addability::{Support, is_emulator, machine_extensions, support, verdict, with_prefs};
use super::machine::databases;

/// What can be done with one machine (one `database` name) of a core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MachineState {
    Available,
    /// A definition already exists; `with_core`: it lists this core, which the machine then needs installed.
    AlreadyAdded {
        with_core: bool,
    },
    /// The core reads none of the CD formats emu-rust reads.
    NoDiscFormat,
    /// The arcade machine exists without this core, which can join it.
    JoinsArcade,
}

impl MachineState {
    /// The user can tick it.
    pub(crate) fn tickable(self) -> bool {
        matches!(self, Self::Available | Self::JoinsArcade)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Machine {
    /// libretro database name; `None` for the 31 cores that name none (one machine, from the core's name).
    pub database: Option<String>,
    pub name: String,
    pub state: MachineState,
    /// What the core makes of it; `Arcade`: the one arcade machine, which every arcade core shares.
    pub support: Support,
    /// The box « this is a computer » was ticked, or the question so answered: set just before the drafting.
    pub computer: bool,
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

const ARCADE_NAME: &str = "Arcade";
/// Of the arcade definition, and no other.
const ARCADE_EXTENSIONS: [&str; 2] = ["zip", "7z"];

/// The id of the arcade machine, when the user added it.
fn arcade_machine(catalog: &Catalog) -> Option<&str> {
    catalog
        .customs()
        .find(|c| catalog.system(&c.id).is_some_and(|s| s.is_arcade()))
        .map(|c| c.id.as_str())
}

fn arcade_line(info: &CoreInfo, catalog: &Catalog) -> Machine {
    let state = match arcade_machine(catalog).and_then(|id| catalog.custom(id)) {
        None => MachineState::Available,
        Some(machine) if machine.cores.iter().any(|c| c == info.id.as_str()) => {
            MachineState::AlreadyAdded { with_core: true }
        }
        Some(_) => MachineState::JoinsArcade,
    };
    Machine {
        database: None,
        name: ARCADE_NAME.to_owned(),
        state,
        support: Support::Arcade,
        computer: false,
    }
}

/// Whether an official machine (`custom` false) or an added one has this `database`.
fn has_system(catalog: &Catalog, database: &str, custom: bool) -> bool {
    catalog
        .systems()
        .iter()
        .chain(catalog.masked_official())
        .any(|s| s.is_custom() == custom && s.libretro_name() == Some(database))
}

/// Whether an added machine of this `database` lists `core`.
fn uses_core(catalog: &Catalog, database: &str, core: &CoreId) -> bool {
    catalog.customs().any(|c| {
        c.cores.iter().any(|x| x == core.as_str())
            && catalog
                .system(&c.id)
                .is_some_and(|s| s.libretro_name() == Some(database))
    })
}

/// The machines of `info` that no official system plays, in the order of [`databases`]. All its arcade databases make one
/// line.
fn machines_of(info: &CoreInfo, catalog: &Catalog, prefs: &CorePreferences) -> Vec<Machine> {
    let emulator = is_emulator(info);
    let databases = databases(info, prefs);
    if databases.is_empty() {
        let supported = support(&info.extensions, None, emulator);
        if supported == Support::Arcade {
            return vec![arcade_line(info, catalog)];
        }
        let raw = info.system_name.as_deref().unwrap_or(&info.display_name);
        let mut added = catalog
            .customs()
            .filter(|c| {
                c.origin.core == info.id.as_str()
                    && catalog
                        .system(&c.id)
                        .is_some_and(|s| s.libretro_name().is_none() && !s.is_arcade())
            })
            .peekable();
        let state = if added.peek().is_some() {
            MachineState::AlreadyAdded {
                with_core: added.any(|c| c.cores.iter().any(|x| x == info.id.as_str())),
            }
        } else {
            MachineState::Available
        };
        return vec![Machine {
            database: None,
            name: normalize_name(raw),
            state,
            support: supported,
            computer: false,
        }];
    }
    let mut machines: Vec<Machine> = Vec::new();
    // A machine an official system plays is not offered at all.
    for database in databases
        .into_iter()
        .filter(|d| !has_system(catalog, d, false))
    {
        let supported = support(&info.extensions, Some(database), emulator);
        if supported == Support::Arcade {
            if !machines.iter().any(|m| m.support == Support::Arcade) {
                machines.push(arcade_line(info, catalog));
            }
            continue;
        }
        let state = if has_system(catalog, database, true) {
            MachineState::AlreadyAdded {
                with_core: uses_core(catalog, database, &info.id),
            }
        } else {
            match supported {
                Support::Cartridge | Support::Disc => MachineState::Available,
                // An arcade board whose core reads no `.zip` is no arcade line.
                _ if known_tier(database) == Some(MachineTier::Arcade) => continue,
                _ => MachineState::NoDiscFormat,
            }
        };
        machines.push(Machine {
            database: Some(database.to_owned()),
            name: normalize_name(database),
            state,
            support: supported,
            computer: false,
        });
    }
    machines
}

/// The rows of the « add » view. `downloadable` tells whether the buildbot offers the core on this platform (or it
/// is installed). Default view: emulators that are not experimental; `show_all`: every core that `addability`
/// accepts, and for a non-emulator nothing greyed. A core an added machine lists and that is not `installed` is
/// kept in both views: its row is where it is installed again. A core with no machine left to show is left out.
/// Every word of `search` must be found, ignoring case and in any order, in the core, the shown machines or, when
/// none is hidden, the system name.
pub(crate) fn add_rows(
    infos: &BTreeMap<CoreId, CoreInfo>,
    downloadable: &dyn Fn(&CoreId) -> bool,
    installed: &dyn Fn(&CoreId) -> bool,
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
            let machines = machines_of(info, catalog, prefs);
            if machines.is_empty() {
                return None;
            }
            // Only the machines on the row count: a supported one must not make the core look addable.
            let supports: Vec<Support> = machines.iter().map(|m| m.support).collect();
            let verdict = with_prefs(verdict(info, &supports), info, prefs);
            if verdict == Addability::NotProposed {
                return None;
            }
            let needed = machines
                .iter()
                .any(|m| m.state == MachineState::AlreadyAdded { with_core: true });
            let wanted = if needed && !installed(&info.id) {
                true
            } else if show_all {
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
                let hidden = databases(info, prefs)
                    .iter()
                    .any(|d| has_system(catalog, d, false));
                if !hidden {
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

/// One definition per chosen machine, with the extensions of its kind (cartridges, CDs or computer); the ids come from `proposed_id` against the systems of `catalog` and the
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
        if machine.support == Support::Arcade {
            drafted
                .drafts
                .push(arcade_draft(info, catalog, now_unix, created_by));
            continue;
        }
        let computer =
            machine.computer && machine.support == Support::Cartridge && !info.is_game_engine();
        let extensions = machine_extensions(raw, machine.database.as_deref(), computer);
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
            computer,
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

/// The arcade definition with the core: the machine as it is plus this core, or a new one.
fn arcade_draft(
    info: &CoreInfo,
    catalog: &Catalog,
    now_unix: u64,
    created_by: &str,
) -> CustomSystemDraft {
    let core = info.id.to_string();
    if let Some(mut draft) =
        arcade_machine(catalog).and_then(|id| CustomSystemDraft::from_custom(catalog, id))
    {
        draft.cores = arcade_cores(&draft.cores, &core);
        return draft;
    }
    CustomSystemDraft {
        id: ARCADE_ID.to_owned(),
        name: ARCADE_NAME.to_owned(),
        database: None,
        extensions: ARCADE_EXTENSIONS.map(str::to_owned).to_vec(),
        dats: Vec::new(),
        screenscraper: None,
        igdb: None,
        cores: arcade_cores(&[], &core),
        ignored_firmware: Vec::new(),
        computer: false,
        origin: DefinitionOrigin {
            core,
            info_name: info.system_name.clone(),
            created_by: created_by.to_owned(),
            created_unix: now_unix,
        },
    }
}

#[cfg(test)]
mod tests {
    use emu_assets::cores::{HwApi, HwApiKind, RenderNeed};

    use super::super::AddWarning;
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
            keyboard: false,
        }
    }

    fn rows_of(list: Vec<CoreInfo>, show_all: bool, search: &str) -> Vec<AddRow> {
        let infos: BTreeMap<CoreId, CoreInfo> =
            list.into_iter().map(|i| (i.id.clone(), i)).collect();
        add_rows(
            &infos,
            &|_| true,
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

    fn catalog_with(drafted: &Drafted) -> (tempfile::TempDir, Catalog) {
        let tmp = tempfile::tempdir().unwrap();
        for draft in &drafted.drafts {
            let catalog = Catalog::load(tmp.path()).catalog;
            emu_library::write_custom(tmp.path(), draft, &catalog).unwrap();
        }
        let catalog = Catalog::load(tmp.path()).catalog;
        (tmp, catalog)
    }

    fn row_of(info: &CoreInfo, catalog: &Catalog) -> Option<AddRow> {
        let infos = BTreeMap::from([(info.id.clone(), info.clone())]);
        let prefs = CorePreferences::builtin();
        add_rows(&infos, &|_| true, &|_| true, catalog, &prefs, true, "").pop()
    }

    fn shown(machines: &[Machine]) -> Vec<(&str, MachineState)> {
        machines
            .iter()
            .map(|m| (m.name.as_str(), m.state))
            .collect()
    }

    fn fbneo() -> CoreInfo {
        info(
            "fbneo",
            &["zip", "7z", "cue", "ccd"],
            &["FBNeo - Arcade Games"],
        )
    }

    fn mame2003_plus() -> CoreInfo {
        info("mame2003_plus", &["zip"], &["MAME 2003-Plus"])
    }

    fn drafted(core: &CoreInfo, catalog: &Catalog) -> Drafted {
        let machines = row_of(core, catalog).unwrap().machines;
        drafts_for(core, &machines, None, catalog, 1, "t")
    }

    #[test]
    fn the_arcade_cores_make_one_machine_with_both() {
        let official = Catalog::official();
        let row = row_of(&mame2003_plus(), &official).unwrap();
        assert_eq!(shown(&row.machines), [("Arcade", MachineState::Available)]);
        let first = drafted(&mame2003_plus(), &official);
        let draft = &first.drafts[0];
        assert_eq!(
            (draft.id.as_str(), draft.name.as_str()),
            ("arcade", "Arcade")
        );
        assert_eq!(draft.extensions, ["zip", "7z"]);
        assert_eq!(draft.database, None);
        assert!(draft.dats.is_empty());
        let (_tmp, catalog) = catalog_with(&first);

        let row = row_of(&fbneo(), &catalog).unwrap();
        assert_eq!(
            shown(&row.machines),
            [("Arcade", MachineState::JoinsArcade)]
        );
        assert!(matches!(row.verdict, Addability::Ok { .. }));
        let joined = drafted(&fbneo(), &catalog);
        assert_eq!(joined.drafts[0].cores, ["fbneo", "mame2003_plus"]);
        assert_eq!(joined.drafts[0].origin.core, "mame2003_plus");
        let row = row_of(&mame2003_plus(), &catalog).unwrap();
        assert_eq!(
            shown(&row.machines),
            [("Arcade", MachineState::AlreadyAdded { with_core: true })]
        );
    }

    #[test]
    fn an_added_machine_tells_whether_it_lists_the_core() {
        let official = Catalog::official();
        let zx = info("zzone", &["tap"], &["Sinclair - ZX Spectrum"]);
        let other = info("zztwo", &["tap"], &["Sinclair - ZX Spectrum"]);
        let nameless = info("zznone", &["zzz"], &[]);
        for core in [&zx, &nameless] {
            let (_tmp, catalog) = catalog_with(&drafted(core, &official));
            let row = row_of(core, &catalog).unwrap();
            assert_eq!(
                row.machines[0].state,
                MachineState::AlreadyAdded { with_core: true }
            );
        }
        let (_tmp, catalog) = catalog_with(&drafted(&zx, &official));
        let row = row_of(&other, &catalog).unwrap();
        assert_eq!(
            row.machines[0].state,
            MachineState::AlreadyAdded { with_core: false }
        );
    }

    #[test]
    fn the_removed_core_of_an_added_machine_is_listed_whatever_the_filter() {
        let plain = info("zzone", &["tap"], &["Sinclair - ZX Spectrum"]);
        let (_tmp, catalog) = catalog_with(&drafted(&plain, &Catalog::official()));
        let mut experimental = plain.clone();
        experimental.experimental = true;
        let mut not_emulator = plain;
        not_emulator.categories = vec!["Game".to_owned()];
        for core in [experimental, not_emulator] {
            let infos = BTreeMap::from([(core.id.clone(), core)]);
            let prefs = CorePreferences::builtin();
            let rows = |installed: bool| {
                add_rows(
                    &infos,
                    &|_| true,
                    &|_| installed,
                    &catalog,
                    &prefs,
                    false,
                    "",
                )
            };
            assert_eq!(rows(false).len(), 1);
            assert!(rows(true).is_empty());
        }
    }

    #[test]
    fn several_arcade_databases_and_no_database_give_one_arcade_line() {
        let official = Catalog::official();
        let several = info("mame_like", &["zip", "chd"], &["MAME", "HBMAME"]);
        let none = info("fbalpha2012_cps1", &["zip", "7z"], &[]);
        for core in [several, none] {
            let row = row_of(&core, &official).unwrap();
            assert_eq!(shown(&row.machines), [("Arcade", MachineState::Available)]);
        }
    }

    #[test]
    fn an_arcade_database_without_zip_makes_no_arcade_line() {
        let official = Catalog::official();
        let geolith = info("geolith", &["neo"], &["SNK - Neo Geo"]);
        let row = row_of(&geolith, &official).unwrap();
        assert_eq!(
            shown(&row.machines),
            [("SNK - Neo Geo", MachineState::Available)]
        );
        assert_eq!(drafted(&geolith, &official).drafts[0].extensions, ["neo"]);

        let cdi = info(
            "same_cdi",
            &["chd", "cue", "iso"],
            &["MAME", "Philips - CD-i"],
        );
        let row = row_of(&cdi, &official).unwrap();
        assert_eq!(
            shown(&row.machines),
            [("Philips - CD-i", MachineState::Available)]
        );
    }

    #[test]
    fn an_archive_only_core_that_is_not_an_emulator_is_not_offered() {
        let mut xrick = info("xrick", &["zip"], &[]);
        xrick.categories = vec!["Game".to_owned()];
        assert_eq!(row_of(&xrick, &Catalog::official()), None);
    }

    #[test]
    fn an_arcade_core_with_hardware_rendering_stays_refused() {
        let mut flycast = info("flycast", &["zip", "chd"], &["Sega - Naomi"]);
        flycast.render = RenderNeed::Hardware(Vec::new());
        let row = row_of(&flycast, &Catalog::official()).unwrap();
        assert_eq!(row.verdict, Addability::HardwareRender);
    }

    #[test]
    fn only_a_core_without_a_list_warns_that_its_files_are_not_checked() {
        let official = Catalog::official();
        let unchecked = |core: &CoreInfo| match row_of(core, &official).unwrap().verdict {
            Addability::Ok { warnings } => warnings.contains(&AddWarning::NoFileCheck),
            other => panic!("{other:?}"),
        };
        assert!(unchecked(&info("fbalpha2012", &["zip"], &[])));
        assert!(!unchecked(&fbneo()));
        assert!(!unchecked(&mame2003_plus()));
        assert!(!unchecked(&info("a_core", &["xyz"], &[])));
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
        let machines = machines_of(&core, &Catalog::official(), &CorePreferences::builtin());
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

    /// The `.info` of b2 names no machine, that of vice_x128 an official one.
    #[test]
    fn the_offered_machines_replace_those_of_the_info() {
        use emu_assets::cores::AddedMachine;
        let offered = |core: &str, database: &str| AddedMachine {
            core: core.into(),
            database: Some(database.into()),
            offered: true,
            ..AddedMachine::default()
        };
        let prefs = CorePreferences::builtin().with_added_machines(vec![
            offered("b2", "Acorn - BBC Micro"),
            offered("vice_x128", "Commodore - 128"),
        ]);
        let b2 = info("b2", &["ssd", "dsd"], &[]);
        let mut x128 = info("vice_x128", &["d64"], &["Commodore - 64"]);
        x128.display_name = "Commodore - C128 (VICE x128)".into();
        let infos: BTreeMap<CoreId, CoreInfo> =
            [b2, x128].into_iter().map(|i| (i.id.clone(), i)).collect();
        let rows = |search: &str| {
            let catalog = Catalog::official();
            add_rows(
                &infos,
                &|_| true,
                &|_| true,
                &catalog,
                &prefs,
                false,
                search,
            )
        };
        let machines: Vec<Vec<String>> = rows("")
            .iter()
            .map(|r| r.machines.iter().map(|m| m.name.clone()).collect())
            .collect();
        assert_eq!(machines, [["Commodore - 128"], ["Acorn - BBC Micro"]]);
        assert_eq!(rows("bbc micro")[0].core.as_str(), "b2");
        assert!(rows("commodore - 64").is_empty());
        for info in infos.values() {
            let verdict = crate::custom::addability_with(info, &prefs);
            assert!(matches!(verdict, Addability::Ok { .. }), "{verdict:?}");
        }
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
        let machines: Vec<Machine> =
            machines_of(&core, &Catalog::official(), &CorePreferences::builtin());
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
        assert_eq!(machine_extensions(&core.extensions, None, false), ["abc"]);
    }
}
