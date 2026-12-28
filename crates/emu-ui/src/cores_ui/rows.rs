//! Pure construction of the rows shown by the cores screen (no I/O, unit-tested).

use std::collections::{BTreeMap, BTreeSet};

use emu_assets::cores::{
    BuildDate, CoreId, CoreInfo, CorePreferences, FirmwareCheck, FirmwareState, FirmwareStatus,
    InstalledCore, Origin, Platform, RemoteCatalog,
};
use emu_library::CustomSystem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Scope {
    /// Cores named by `cores.toml` (plus anything installed).
    #[default]
    Release,
    /// The whole catalog.
    All,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RowFilter {
    pub scope: Scope,
    /// Case-insensitive substring of the id, the display name or the name of a system it serves (« 3DO »,
    /// « PlayStation »).
    pub search: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoreState {
    NotInstalled,
    UpToDate,
    UpdateAvailable,
    /// Hand-placed file: usable, never verified nor updated.
    Manual,
    /// Hash differs from the recorded one: never loaded.
    Tampered,
}

/// Checks done outside `rows` (they hash files).
#[derive(Debug, Default)]
pub(crate) struct Checks {
    pub tampered: BTreeSet<CoreId>,
    pub firmware: BTreeMap<CoreId, Vec<FirmwareStatus>>,
    /// The 3.0 check (`check_core_firmware`, default variant) of cores that have a `required_firmware` table or
    /// a built-in ROM: it replaces the `.info` summary of their row.
    pub required: BTreeMap<CoreId, FirmwareCheck>,
    /// Original files that improve each installed core (7.1, ADR 0023 §5).
    pub enhancements: BTreeMap<CoreId, Vec<crate::firmware_hints::CoreEnhancement>>,
    /// PlayStation BIOS files present, by name: region recognised and alias status (ADR 0021 amendment).
    pub ps1: BTreeMap<String, crate::ps1_bios::Ps1Seen>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoreRow {
    pub id: CoreId,
    pub name: String,
    pub systems: Vec<String>,
    pub license: Option<String>,
    pub state: CoreState,
    pub installed: Option<BuildDate>,
    pub available: Option<BuildDate>,
    pub pinned: bool,
    pub has_previous: bool,
    pub in_use: bool,
    pub recommended: bool,
    pub firmware_missing: usize,
    pub firmware_wrong: usize,
    /// 3.0 check of the row, when the core has one (`Checks::required`).
    pub required: Option<FirmwareCheck>,
    pub downloadable: bool,
}

impl CoreRow {
    pub fn is_installed(&self) -> bool {
        self.state != CoreState::NotInstalled
    }

    pub fn can_update(&self) -> bool {
        self.state == CoreState::UpdateAvailable && !self.pinned && !self.in_use
    }
}

/// Library system names for `.info` database names (`Nintendo - Game Boy` → « Game Boy »).
fn system_names(info: Option<&CoreInfo>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for db in info.map_or(&[][..], |i| i.databases.as_slice()) {
        let name = emu_library::systems()
            .iter()
            .find(|s| s.libretro_name() == Some(db.as_str()))
            .map_or_else(|| db.clone(), |s| s.name.clone());
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Lower-case names of the systems each core serves (search): libretro database name, catalogue name and id.
fn served_systems(prefs: &CorePreferences) -> BTreeMap<&CoreId, Vec<String>> {
    let mut out: BTreeMap<&CoreId, Vec<String>> = BTreeMap::new();
    for (database, cores) in prefs.systems() {
        let mut names = vec![database.to_lowercase()];
        if let Some(s) = emu_library::systems()
            .iter()
            .find(|s| s.core_key() == database)
        {
            names.push(s.name.to_lowercase());
            names.push(s.id.to_lowercase());
        }
        for core in cores {
            out.entry(core).or_default().extend(names.iter().cloned());
        }
    }
    out
}

pub(crate) fn rows(
    installed: &[InstalledCore],
    catalog: Option<&RemoteCatalog>,
    infos: &BTreeMap<CoreId, CoreInfo>,
    prefs: &CorePreferences,
    filter: &RowFilter,
    in_use: Option<&CoreId>,
    checks: &Checks,
) -> Vec<CoreRow> {
    // A core of a system the user added (not in `cores.toml`) is theirs, not a recommendation.
    let recommended: BTreeSet<&CoreId> = prefs
        .systems()
        .flat_map(|(_, cores)| cores.iter().take(1))
        .filter(|core| prefs.is_examined(core))
        .collect();
    let wanted: BTreeSet<&CoreId> = prefs
        .systems()
        .flat_map(|(_, cores)| cores.iter())
        .collect();
    let by_id: BTreeMap<&CoreId, &InstalledCore> = installed.iter().map(|c| (&c.id, c)).collect();

    let mut ids: BTreeSet<&CoreId> = by_id.keys().copied().collect();
    match filter.scope {
        Scope::Release => ids.extend(wanted.iter().copied()),
        Scope::All => {
            ids.extend(wanted.iter().copied());
            if let Some(c) = catalog {
                ids.extend(c.cores.keys());
            }
        }
    }

    let needle = filter.search.trim().to_lowercase();
    let systems = served_systems(prefs);
    let mut out: Vec<CoreRow> = ids
        .into_iter()
        .filter_map(|id| {
            let info = infos.get(id);
            let name = info.map_or_else(
                || id.as_str().to_owned(),
                |i| crate::ui::text::sanitize_core_text(&i.display_name),
            );
            if !needle.is_empty()
                && !name.to_lowercase().contains(&needle)
                && !id.as_str().to_lowercase().contains(&needle)
                && !systems
                    .get(id)
                    .is_some_and(|names| names.iter().any(|n| n.contains(&needle)))
            {
                return None;
            }
            let remote = catalog.and_then(|c| c.cores.get(id));
            let local = by_id.get(id);
            let (state, installed_date, pinned) = match local.map(|c| &c.origin) {
                None => (CoreState::NotInstalled, None, false),
                Some(Origin::Manual) => (CoreState::Manual, None, false),
                Some(Origin::Buildbot {
                    date,
                    crc32,
                    pinned,
                    ..
                }) => {
                    let state = if checks.tampered.contains(id) {
                        CoreState::Tampered
                    } else if remote.is_some_and(|r| r.crc32 != *crc32) {
                        CoreState::UpdateAvailable
                    } else {
                        CoreState::UpToDate
                    };
                    (state, Some(*date), *pinned)
                }
            };
            let (mut missing, mut wrong) = (0, 0);
            let required = checks.required.get(id).cloned();
            let info_checks = if required.is_some() {
                None
            } else {
                checks.firmware.get(id)
            };
            for f in info_checks.into_iter().flatten() {
                if f.spec.optional {
                    continue;
                }
                match f.state {
                    FirmwareState::Missing => missing += 1,
                    FirmwareState::WrongHash { .. } => wrong += 1,
                    _ => {}
                }
            }
            Some(CoreRow {
                id: id.clone(),
                name,
                systems: system_names(info),
                license: info.and_then(|i| i.license.clone()),
                state,
                installed: installed_date,
                available: remote.map(|r| r.date),
                pinned,
                has_previous: local.is_some_and(|c| c.has_previous),
                in_use: in_use == Some(id),
                recommended: recommended.contains(id),
                firmware_missing: missing,
                firmware_wrong: wrong,
                required,
                downloadable: remote.is_some(),
            })
        })
        .collect();
    // Installed first, then recommended, then by name.
    out.sort_by(|a, b| {
        b.is_installed()
            .cmp(&a.is_installed())
            .then(b.recommended.cmp(&a.recommended))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// Cores to install for "install recommended cores": the first core of each system, not installed yet. A core
/// that `cores.toml` does not list (a system the user added) is never part of it.
pub(crate) fn recommended_missing(
    prefs: &CorePreferences,
    installed: &[InstalledCore],
) -> Vec<CoreId> {
    let mut out: Vec<CoreId> = Vec::new();
    for (_, cores) in prefs.systems() {
        if let Some(first) = cores.first()
            && prefs.is_examined(first)
            && !out.contains(first)
            && !installed.iter().any(|c| &c.id == first)
        {
            out.push(first.clone());
        }
    }
    out
}

/// A required BIOS file that is not there, and the installed cores that ask for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MissingBios {
    pub file: String,
    pub cores: Vec<CoreId>,
}

/// Required files that no launch could do without. `ignored`: files the user ignored, see [`ignored_firmware`].
/// `prefs`: which tables are by region.
pub(crate) fn missing_bios(
    prefs: &CorePreferences,
    installed: &[InstalledCore],
    checks: &Checks,
    ignored: &BTreeMap<CoreId, BTreeSet<String>>,
) -> Vec<MissingBios> {
    let mut out: Vec<MissingBios> = Vec::new();
    for InstalledCore { id, .. } in installed {
        let files: Vec<&String> = match checks.required.get(id) {
            Some(check) => {
                // The BIOS of any region will do as long as the region of the game is unknown.
                let other_region =
                    !check.others_present.is_empty() && !super::region_files(prefs, id).is_empty();
                let missing = check.state == FirmwareState::Missing && !other_region;
                check.wanted.iter().filter(|_| missing).collect()
            }
            None => checks
                .firmware
                .get(id)
                .into_iter()
                .flatten()
                .filter(|f| !f.spec.optional && f.state == FirmwareState::Missing)
                .map(|f| &f.spec.path)
                .collect(),
        };
        for file in files {
            if ignored.get(id).is_some_and(|files| files.contains(file)) {
                continue;
            }
            match out.iter_mut().find(|m| m.file == *file) {
                Some(m) if m.cores.contains(id) => {}
                Some(m) => m.cores.push(id.clone()),
                None => out.push(MissingBios {
                    file: file.clone(),
                    cores: vec![id.clone()],
                }),
            }
        }
    }
    out
}

/// Files ignored by every system of the user that runs on a core. A core of `cores.toml` is left out: an official
/// system may need the file.
pub(crate) fn ignored_firmware<'a>(
    prefs: &CorePreferences,
    customs: impl Iterator<Item = &'a CustomSystem>,
) -> BTreeMap<CoreId, BTreeSet<String>> {
    let mut out: BTreeMap<CoreId, BTreeSet<String>> = BTreeMap::new();
    for custom in customs {
        let files: BTreeSet<String> = custom.ignored_firmware.iter().cloned().collect();
        for core in custom.cores.iter().filter_map(|c| CoreId::new(c)) {
            if !prefs.is_examined(&core) {
                out.entry(core)
                    .and_modify(|kept| kept.retain(|f| files.contains(f)))
                    .or_insert_with(|| files.clone());
            }
        }
    }
    out
}

/// Systems (libretro database names) whose core in use is installed while another one is recommended on `platform`.
pub(crate) fn better_core_systems(
    prefs: &CorePreferences,
    installed: &[InstalledCore],
    platform: Option<Platform>,
) -> Vec<String> {
    let Some(platform) = platform else {
        return Vec::new();
    };
    let recommended = |core: &CoreId| prefs.recommended_on(core).contains(&platform);
    prefs
        .systems()
        .filter(|(_, cores)| {
            cores.split_first().is_some_and(|(used, others)| {
                installed.iter().any(|c| c.id == *used)
                    && !recommended(used)
                    && others.iter().any(recommended)
            })
        })
        .map(|(system, _)| system.to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use emu_assets::LocalizedText;
    use emu_assets::cores::{FirmwareSpec, RemoteCore, parse_info};
    use std::path::PathBuf;

    fn id(s: &str) -> CoreId {
        CoreId::new(s).unwrap()
    }

    fn date(d: u8) -> BuildDate {
        BuildDate::parse(&format!("2026-11-{d:02}")).unwrap()
    }

    fn managed(name: &str, crc: u32, pinned: bool) -> InstalledCore {
        InstalledCore {
            id: id(name),
            path: PathBuf::from(format!("{name}_libretro.so")),
            origin: Origin::Buildbot {
                url: String::new(),
                date: date(1),
                crc32: crc,
                sha256: [0; 32],
                size: 1,
                installed_unix: 0,
                pinned,
            },
            has_previous: true,
        }
    }

    fn remote(name: &str, crc: u32) -> RemoteCore {
        RemoteCore {
            id: id(name),
            file_name: format!("{name}_libretro.so.zip"),
            date: date(5),
            crc32: crc,
        }
    }

    fn catalog(cores: &[RemoteCore]) -> RemoteCatalog {
        RemoteCatalog {
            fetched_unix: 1,
            cores: cores.iter().map(|c| (c.id.clone(), c.clone())).collect(),
        }
    }

    fn find<'a>(rows: &'a [CoreRow], name: &str) -> &'a CoreRow {
        rows.iter().find(|r| r.id.as_str() == name).unwrap()
    }

    fn default_rows(
        installed: &[InstalledCore],
        cat: Option<&RemoteCatalog>,
        filter: &RowFilter,
        in_use: Option<&CoreId>,
        checks: &Checks,
    ) -> Vec<CoreRow> {
        rows(
            installed,
            cat,
            &BTreeMap::new(),
            &CorePreferences::builtin(),
            filter,
            in_use,
            checks,
        )
    }

    #[test]
    fn states_follow_origin_crc_and_checks() {
        let installed = [
            managed("gambatte", 1, false),
            managed("snes9x", 1, true),
            managed("mesen", 7, false),
            InstalledCore {
                id: id("handmade"),
                path: PathBuf::new(),
                origin: Origin::Manual,
                has_previous: false,
            },
        ];
        let cat = catalog(&[
            remote("gambatte", 1),
            remote("snes9x", 2),
            remote("mesen", 8),
        ]);
        let mut checks = Checks::default();
        checks.tampered.insert(id("mesen"));
        let r = default_rows(&installed, Some(&cat), &RowFilter::default(), None, &checks);
        assert_eq!(find(&r, "gambatte").state, CoreState::UpToDate);
        let s = find(&r, "snes9x");
        assert_eq!(s.state, CoreState::UpdateAvailable);
        assert!(s.pinned && !s.can_update());
        assert_eq!(find(&r, "mesen").state, CoreState::Tampered);
        assert_eq!(find(&r, "handmade").state, CoreState::Manual);
        assert_eq!(find(&r, "genesis_plus_gx").state, CoreState::NotInstalled);
        assert!(find(&r, "gambatte").recommended);
        // picodrive is the first (recommended) core of the 32X since 6.0; vbam stays a non-first core.
        assert!(find(&r, "picodrive").recommended);
        assert!(!find(&r, "vbam").recommended);
    }

    #[test]
    fn without_catalog_nothing_is_outdated() {
        let r = default_rows(
            &[managed("gambatte", 1, false)],
            None,
            &RowFilter::default(),
            None,
            &Checks::default(),
        );
        assert_eq!(find(&r, "gambatte").state, CoreState::UpToDate);
        assert!(!find(&r, "gambatte").downloadable);
    }

    #[test]
    fn scope_and_search_filter() {
        let cat = catalog(&[remote("gambatte", 1), remote("zzz_exotic", 1)]);
        let release = default_rows(
            &[],
            Some(&cat),
            &RowFilter::default(),
            None,
            &Checks::default(),
        );
        assert!(release.iter().all(|r| r.id.as_str() != "zzz_exotic"));
        let all = RowFilter {
            scope: Scope::All,
            search: String::new(),
        };
        let r = default_rows(&[], Some(&cat), &all, None, &Checks::default());
        assert!(r.iter().any(|r| r.id.as_str() == "zzz_exotic"));
        let search = RowFilter {
            scope: Scope::All,
            search: " EXOT ".into(),
        };
        let r = default_rows(&[], Some(&cat), &search, None, &Checks::default());
        assert_eq!(r.len(), 1);
        // Installed cores are always listed, even outside the 1.0 scope.
        let r = default_rows(
            &[managed("zzz_exotic", 1, false)],
            None,
            &RowFilter::default(),
            None,
            &Checks::default(),
        );
        assert_eq!(r[0].id.as_str(), "zzz_exotic");
    }

    fn search(s: &str) -> RowFilter {
        RowFilter {
            scope: Scope::Release,
            search: s.into(),
        }
    }

    fn ids(r: &[CoreRow]) -> Vec<&str> {
        r.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn search_finds_cores_by_system_name() {
        let r = default_rows(&[], None, &search("3DO"), None, &Checks::default());
        assert_eq!(ids(&r), ["opera"]);
        let r = default_rows(&[], None, &search("playstation"), None, &Checks::default());
        let found = ids(&r);
        for core in ["mednafen_psx", "pcsx_rearmed", "swanstation"] {
            assert!(found.contains(&core), "{core} missing from {found:?}");
        }
        // The id and the display name still match.
        let r = default_rows(&[], None, &search("opera"), None, &Checks::default());
        assert_eq!(ids(&r), ["opera"]);
    }

    #[test]
    fn in_use_and_ordering() {
        let installed = [managed("snes9x", 1, false)];
        let used = id("snes9x");
        let r = default_rows(
            &installed,
            None,
            &RowFilter::default(),
            Some(&used),
            &Checks::default(),
        );
        assert_eq!(r[0].id.as_str(), "snes9x");
        assert!(r[0].in_use && !r[0].can_update());
        assert!(!find(&r, "gambatte").in_use);
    }

    #[test]
    fn names_systems_and_firmware_summary() {
        let info = parse_info(
            id("gambatte"),
            "display_name = \"Nintendo - Game Boy / Color (Gambatte)\"\nlicense = \"GPLv2\"\n\
             database = \"Nintendo - Game Boy|Nintendo - Game Boy Color\"\n\
             firmware_count = 1\nfirmware0_desc = \"bios\"\nfirmware0_path = \"gb_bios.bin\"\n\
             firmware0_opt = \"false\"\n",
        )
        .unwrap();
        let infos = BTreeMap::from([(id("gambatte"), info.clone())]);
        let mut checks = Checks::default();
        checks.firmware.insert(
            id("gambatte"),
            vec![FirmwareStatus {
                spec: info.firmware[0].clone(),
                state: FirmwareState::Missing,
            }],
        );
        let r = rows(
            &[managed("gambatte", 1, false)],
            None,
            &infos,
            &CorePreferences::builtin(),
            &RowFilter::default(),
            None,
            &checks,
        );
        let g = find(&r, "gambatte");
        assert_eq!(g.name, "Nintendo - Game Boy / Color (Gambatte)");
        assert_eq!(g.license.as_deref(), Some("GPLv2"));
        assert_eq!(g.systems.len(), 2);
        assert_eq!(g.firmware_missing, usize::from(!info.firmware[0].optional));
    }

    #[test]
    fn recommended_is_first_core_per_system_not_installed() {
        let prefs = CorePreferences::builtin();
        let all = recommended_missing(&prefs, &[]);
        let names: Vec<&str> = all.iter().map(CoreId::as_str).collect();
        // Mega CD (2.1) shares genesis_plus_gx with the Mega Drive; the Amiga (3.0) adds puae, the PC (4.0)
        // dosbox_pure, the 5.0 cap32 (CPC) and vice_x64 (C64).
        let expected = [
            "genesis_plus_gx",
            "snes9x",
            "gambatte",
            "mesen",
            "hatari",
            "puae",
            "dosbox_pure",
            "cap32",
            "vice_x64",
            // 6.0: GBA (mgba) and 32X (picodrive).
            "mgba",
            "picodrive",
            // 7.0: PlayStation (pcsx_rearmed; swanstation and mednafen_psx are alternatives) and 3DO (opera).
            "pcsx_rearmed",
            "opera",
        ];
        for expected in expected {
            assert!(names.contains(&expected), "{names:?}");
        }
        assert_eq!(names.len(), expected.len());
        let some = recommended_missing(&prefs, &[managed("snes9x", 1, false)]);
        assert_eq!(some.len(), expected.len() - 1);
    }

    #[test]
    fn the_core_of_a_system_the_user_added_is_not_recommended() {
        let prefs = CorePreferences::builtin().with_custom_systems(
            &[("Acme - Fictional".to_owned(), vec![id("fictional")])],
            &[],
        );
        assert!(!recommended_missing(&prefs, &[]).contains(&id("fictional")));
        let rows = rows(
            &[],
            None,
            &BTreeMap::new(),
            &prefs,
            &RowFilter::default(),
            None,
            &Checks::default(),
        );
        assert!(
            rows.iter()
                .all(|r| r.id != id("fictional") || !r.recommended)
        );
    }

    #[test]
    fn the_removed_core_of_an_added_system_stays_in_the_supported_list_to_be_installed_again() {
        let prefs = CorePreferences::builtin().with_custom_systems(
            &[("Sinclair - ZX Spectrum".to_owned(), vec![id("zzspec")])],
            &[],
        );
        let catalog = catalog(&[remote("zzspec", 1)]);
        let rows = rows(
            &[],
            Some(&catalog),
            &BTreeMap::new(),
            &prefs,
            &RowFilter::default(),
            None,
            &Checks::default(),
        );
        let row = find(&rows, "zzspec");
        assert_eq!(row.state, CoreState::NotInstalled);
        assert!(row.downloadable);
    }

    fn check(wanted: &str, state: FirmwareState, others: &[&str]) -> FirmwareCheck {
        FirmwareCheck {
            wanted: Some(wanted.to_owned()),
            state,
            others_present: others.iter().map(|f| (*f).to_owned()).collect(),
        }
    }

    fn status(path: &str, optional: bool, state: FirmwareState) -> FirmwareStatus {
        FirmwareStatus {
            spec: FirmwareSpec {
                path: path.to_owned(),
                description: String::new(),
                optional,
                hash: None,
            },
            state,
        }
    }

    /// Files missing for `installed`, as `file: core, core`.
    fn missing(installed: &[&str], checks: &Checks) -> Vec<String> {
        let installed: Vec<InstalledCore> =
            installed.iter().map(|c| managed(c, 1, false)).collect();
        let prefs = CorePreferences::builtin();
        missing_bios(&prefs, &installed, checks, &BTreeMap::new())
            .iter()
            .map(|m| {
                let cores: Vec<&str> = m.cores.iter().map(CoreId::as_str).collect();
                format!("{}: {}", m.file, cores.join(", "))
            })
            .collect()
    }

    #[test]
    fn a_missing_required_bios_counts_once_whatever_the_number_of_cores() {
        let mut checks = Checks::default();
        for core in ["opera", "hatari"] {
            let state = check("bios.bin", FirmwareState::Missing, &[]);
            checks.required.insert(id(core), state);
        }
        // Without the check of `cores.toml`: the `.info`.
        checks.firmware.insert(
            id("handmade"),
            vec![
                status("bios.bin", false, FirmwareState::Missing),
                status("other.bin", false, FirmwareState::Missing),
            ],
        );
        assert_eq!(
            missing(&["opera", "hatari", "handmade"], &checks),
            ["bios.bin: opera, hatari, handmade", "other.bin: handmade"]
        );
    }

    #[test]
    fn only_a_missing_required_file_of_an_installed_core_counts() {
        let label = LocalizedText::same("X");
        for state in [
            FirmwareState::Ok,
            FirmwareState::Unverified,
            FirmwareState::WrongHash { md5: [0; 16] },
            FirmwareState::Free {
                label: label.clone(),
            },
            FirmwareState::CoreFallback {
                label: label.clone(),
            },
            FirmwareState::Builtin { label },
        ] {
            let mut checks = Checks::default();
            let required = check("bios.bin", state.clone(), &[]);
            checks.required.insert(id("opera"), required);
            let info = vec![status("a.bin", false, state.clone())];
            checks.firmware.insert(id("handmade"), info);
            let found = missing(&["opera", "handmade"], &checks);
            assert!(found.is_empty(), "{state:?}: {found:?}");
        }
        let mut checks = Checks::default();
        let absent = check("bios.bin", FirmwareState::Missing, &[]);
        checks.required.insert(id("opera"), absent);
        assert!(missing(&["handmade"], &checks).is_empty(), "not installed");
        let info = vec![status("a.bin", true, FirmwareState::Missing)];
        checks.firmware.insert(id("handmade"), info);
        assert!(missing(&["handmade"], &checks).is_empty(), "optional");
        // The check of `cores.toml` replaces the `.info`.
        let present = check("bios.bin", FirmwareState::Ok, &[]);
        checks.required.insert(id("opera"), present);
        let info = vec![status("a.bin", false, FirmwareState::Missing)];
        checks.firmware.insert(id("opera"), info);
        assert!(missing(&["opera"], &checks).is_empty());
    }

    #[test]
    fn the_bios_of_another_region_is_enough_but_not_the_one_of_another_model() {
        let mut checks = Checks::default();
        let europe = check("bios_CD_E.bin", FirmwareState::Missing, &["bios_CD_U.bin"]);
        checks.required.insert(id("genesis_plus_gx"), europe);
        assert!(missing(&["genesis_plus_gx"], &checks).is_empty());
        let none = check("bios_CD_E.bin", FirmwareState::Missing, &[]);
        checks.required.insert(id("genesis_plus_gx"), none);
        assert_eq!(
            missing(&["genesis_plus_gx"], &checks),
            ["bios_CD_E.bin: genesis_plus_gx"]
        );
        let amiga = check(
            "kick34005.A500",
            FirmwareState::Missing,
            &["kick40068.A1200"],
        );
        checks.required.insert(id("puae"), amiga);
        assert_eq!(missing(&["puae"], &checks), ["kick34005.A500: puae"]);
    }

    fn custom(system: &str, cores: &[&str], ignored: &[&str]) -> CustomSystem {
        let owned = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect();
        CustomSystem {
            id: system.to_owned(),
            cores: owned(cores),
            ignored_firmware: owned(ignored),
            origin: emu_library::DefinitionOrigin {
                core: cores[0].to_owned(),
                info_name: None,
                created_by: "t".to_owned(),
                created_unix: 1,
            },
            file: PathBuf::new(),
        }
    }

    #[test]
    fn a_file_ignored_by_every_system_of_the_player_is_not_missing() {
        let prefs = CorePreferences::builtin();
        let customs = [
            custom("a", &["shared", "opera"], &["one.bin", "two.bin"]),
            custom("b", &["shared"], &["two.bin"]),
            custom("c", &["alone"], &["three.bin"]),
        ];
        let ignored = ignored_firmware(&prefs, customs.iter());
        let files = |core: &str| -> Vec<&str> {
            let files = ignored.get(&id(core));
            files.into_iter().flatten().map(String::as_str).collect()
        };
        assert_eq!(files("shared"), ["two.bin"], "`b` needs the other one");
        assert_eq!(files("alone"), ["three.bin"]);
        assert!(files("opera").is_empty(), "an official system needs it");

        let mut checks = Checks::default();
        let info = ["one.bin", "two.bin"].map(|f| status(f, false, FirmwareState::Missing));
        checks.firmware.insert(id("shared"), info.to_vec());
        let installed = [managed("shared", 1, false)];
        let found = missing_bios(&prefs, &installed, &checks, &ignored);
        let found: Vec<&str> = found.iter().map(|m| m.file.as_str()).collect();
        assert_eq!(found, ["one.bin"]);
    }

    #[test]
    fn a_better_core_is_signalled_where_it_is_recommended_and_not_used() {
        let mac = Some(Platform::MacosX86_64);
        let prefs = CorePreferences::builtin();
        let (amiga, _) = prefs
            .systems()
            .find(|(_, cores)| cores.contains(&id("puae2021")))
            .unwrap();
        let puae = [managed("puae", 1, false)];
        assert_eq!(better_core_systems(&prefs, &puae, mac), [amiga]);
        for platform in [None, Some(Platform::LinuxX86_64)] {
            assert!(better_core_systems(&prefs, &puae, platform).is_empty());
        }
        // The core in use is not installed: nothing to replace.
        let other = [managed("puae2021", 1, false)];
        assert!(better_core_systems(&prefs, &other, mac).is_empty());
        assert!(better_core_systems(&prefs, &[], mac).is_empty());
        // The recommended core is used already.
        let chosen = BTreeMap::from([(amiga.to_owned(), "puae2021".to_owned())]);
        let used = CorePreferences::builtin().with_overrides(&chosen);
        let both = [managed("puae", 1, false), managed("puae2021", 1, false)];
        assert!(better_core_systems(&used, &both, mac).is_empty());
    }
}
