//! Custom systems in the library (ADR 0025 §2, §9, §10): the « Systèmes non testés » section of the settings
//! (edit, delete, restore, forget), the problems of the definitions, the publication of the catalog after a change
//! (deferred while a scan or a tidying runs), and what follows the addition of a system.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{Button, CollapsingHeader, Key, RichText, TextEdit, Ui};
use emu_assets::cores::{CoreError, CoreId, CoreManager};
use emu_assets::jobs::{Job, JobEvent};
use emu_library::{
    ARCADE_ID, CUSTOM_DISC_EXTENSIONS, Catalog, CatalogLoad, CustomSystemDraft, DatSource,
    DefinitionError, DefinitionProblem, ForgetDats, ForgetScope, LibraryError, RetiredSystem,
    Retirement, SwitchKind, SwitchMove, SwitchProposal, SystemInfo, TidyOptions,
    custom_games_on_disk, normalize_name, open_switch, parse_bounded_toml, restore_custom,
    retire_custom, retired_customs, validate_custom, write_custom,
};
use emu_runtime::{FileMode, write_atomic};

use super::arcade_lists::spawn_list_download;
use super::settings::help_anchor;
use super::tidy::switch::{EndBlock, EndDue};
use super::tidy::text as tidy_text;
use super::worker::{FoundDat, FoundDatabase, search_dats_from, search_sources};
use super::{Dialog, Level, LibraryUi, notify, text, transfer_text, weak};
use crate::cores_ui;
use crate::custom::transfer::{self, Exported, Keep, LeftOut, MachineFile, TransferError};
use crate::file_picker::{self, BrowserOutcome, FileBrowser, PickerBackend};
use crate::lang::{self, Message, Tr};

/// What a change of nature of an added machine does, to be said before it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NatureChange {
    /// It becomes a computer.
    computer: bool,
    /// It stops taking `img`, so the next scan drops those games.
    loses_img: bool,
}

/// The change from the machine `before` to one that is a computer or not.
fn nature_change(before: &CustomSystemDraft, computer: bool) -> Option<NatureChange> {
    (before.computer != computer).then(|| NatureChange {
        computer,
        loses_img: !computer && before.extensions.iter().any(|e| e == "img"),
    })
}

/// That of the machine `draft` replaces, if any.
fn replaced_nature(catalog: &Catalog, draft: &CustomSystemDraft) -> Option<NatureChange> {
    let mine = CustomSystemDraft::from_custom(catalog, &draft.id)?;
    nature_change(&mine, draft.computer)
}

fn lists_img(extensions: &str) -> bool {
    extensions
        .split([',', ';', ' '])
        .any(|e| e.trim().trim_start_matches('.').eq_ignore_ascii_case("img"))
}

/// Shown before the change of nature is written.
fn draw_nature_warning(ui: &mut Ui, l: lang::Lang, change: NatureChange) {
    let warning = if change.computer {
        text::NATURE_TO_COMPUTER
    } else {
        text::NATURE_TO_CONSOLE
    };
    ui.colored_label(super::WARNING, warning.get(l));
    if change.loses_img {
        ui.colored_label(super::WARNING, text::NATURE_LOSES_IMG.get(l));
    }
}

/// Files of the games found under `roms/<id>/` that the refusal lists at most.
const GAMES_LISTED: usize = 20;

/// A definition problem line, or the group of files ignored beyond the bound.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct ProblemSummary {
    /// One line per refused definition (« fichier : raison »).
    pub lines: Vec<Message>,
    /// File names beyond the bound: one line in the page, the names in a folded list.
    pub too_many: Vec<String>,
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(super) fn summarize_problems(problems: &[DefinitionProblem]) -> ProblemSummary {
    let mut summary = ProblemSummary::default();
    for problem in problems {
        let name = file_name(&problem.file);
        if matches!(problem.error, DefinitionError::TooManyDefinitions) {
            summary.too_many.push(name);
        } else {
            summary.lines.push(Message::new(|l| {
                text::definition_problem(l, &name, &text::definition_error(l, &problem.error))
            }));
        }
    }
    summary
}

/// A retired definition as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RetiredRow {
    pub retired: RetiredSystem,
    /// Name of the official system that replaced it (`Replaced` only, read from the retired file).
    pub replaced_by: Option<String>,
    /// « Restaurer »: only a definition the user removed, and only while no definition has its id again.
    pub can_restore: bool,
    /// « Oublier ses jeux »: offered for every retired definition (a replaced one included, ADR 0025 §10). While an
    /// active system has this id (an official one, or the definition recreated), only the rows it does not accept
    /// are forgotten (`ForgetScope::Frozen`): its own rows are never touched; see [`forget_plan`].
    pub can_forget: bool,
}

pub(super) fn retired_rows(retired: Vec<RetiredSystem>, catalog: &Catalog) -> Vec<RetiredRow> {
    retired
        .into_iter()
        .map(|retired| {
            let replaced_by = match retired.why {
                Retirement::Replaced => replaced_by_name(&retired.file, catalog),
                _ => None,
            };
            RetiredRow {
                can_restore: retired.why == Retirement::Removed
                    && catalog.custom(&retired.id).is_none(),
                can_forget: true,
                replaced_by,
                retired,
            }
        })
        .collect()
}

/// The official system that has the `database` of a retired definition (the file is read once, bounded).
fn replaced_by_name(file: &Path, catalog: &Catalog) -> Option<String> {
    use std::io::Read as _;
    let mut raw = String::new();
    std::fs::File::open(file)
        .ok()?
        .take(emu_library::MAX_DEFINITION_SIZE)
        .read_to_string(&mut raw)
        .ok()?;
    let table = parse_bounded_toml(&raw).ok()?;
    let database = table.get("system")?.get("database")?.as_str()?;
    catalog
        .systems()
        .iter()
        .chain(catalog.masked_official())
        .find(|s| !s.is_custom() && s.libretro_name() == Some(database))
        .map(|s| s.name.clone())
}

/// What « Oublier ses jeux » of a retired definition forgets, from the catalog read now: the whole system when no
/// active system has its id, else only the frozen rows (the DAT imports stay: they are the active system's).
pub(super) fn forget_plan<'a>(catalog: &'a Catalog, id: &str) -> (ForgetDats, ForgetScope<'a>) {
    if catalog.system(id).is_some() {
        (ForgetDats::Keep, ForgetScope::Frozen(catalog))
    } else {
        (ForgetDats::Remove, ForgetScope::All)
    }
}

/// How a definition is deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DeleteKind {
    /// Rows hidden, definition retired.
    Plain,
    /// Same id as an official system, other database: its rows are the official's. Carries that system's name.
    Uncertain { official: String },
}

pub(super) fn delete_kind(switches: &[SwitchProposal], id: &str) -> DeleteKind {
    switches
        .iter()
        .find(|p| p.custom_id == id && matches!(p.kind, SwitchKind::Uncertain))
        .map_or(DeleteKind::Plain, |p| DeleteKind::Uncertain {
            official: p.official.name.clone(),
        })
}

/// The refusal text when a switch journal blocks `id`, or when the journals cannot be read (nothing is changed
/// then). `None`: the definition may be touched.
pub(super) fn switch_refusal(
    open: Result<Option<SwitchMove>, LibraryError>,
    id: &str,
) -> Option<Message> {
    match open {
        Ok(Some(switch)) if switch.custom_id == id => {
            Some(Message::new(|l| text::custom_switch_open(l, id)))
        }
        Ok(_) => None,
        Err(e) => {
            let e = e.to_string();
            Some(Message::new(|l| text::custom_switch_unreadable(l, &e)))
        }
    }
}

/// `Err((files, more))` while games of the definition are still under `roms/<id>/` (relative to the root, sorted):
/// the deletion of an uncertain conflict is refused (ADR 0025 §9). The disk is read, never the rows.
pub(super) fn uncertain_delete_check(
    roms_root: &Path,
    catalog: &Catalog,
    id: &str,
    limit: usize,
) -> Result<(), (Vec<String>, bool)> {
    let found = custom_games_on_disk(roms_root, catalog, id, limit + 1).map_err(|e| {
        let e = super::tidy::text::relativize(&e.to_string(), roms_root);
        (vec![e], false)
    })?;
    if found.is_empty() {
        return Ok(());
    }
    let more = found.len() > limit;
    let files = found
        .iter()
        .take(limit)
        .map(|f| f.strip_prefix(roms_root).unwrap_or(f).display().to_string())
        .collect();
    Err((files, more))
}

/// The cause of a failure, in English whatever the language.
fn untranslated(cause: &dyn std::fmt::Display) -> Message {
    Message::same(cause.to_string())
}

/// Title and text of the notice of an addition. A core that joined the arcade machine is named; the machine is not said
/// added again.
fn added_notice(
    l: lang::Lang,
    names: &[String],
    ids: &[String],
    existing: &[String],
    joined: Option<&str>,
) -> (&'static str, String) {
    let Some(core) = joined else {
        let body = text::added_body(l, names, ids, existing);
        return (text::ADDED_TITLE.get(l), body);
    };
    let new = |id: &&String| id.as_str() != ARCADE_ID;
    let (new_names, new_ids): (Vec<String>, Vec<String>) = names
        .iter()
        .zip(ids)
        .filter(|(_, id)| new(id))
        .map(|(name, id)| (name.clone(), id.clone()))
        .unzip();
    let joined = text::joined_arcade_body(l, core);
    if new_ids.is_empty() {
        return (text::JOINED_TITLE.get(l), joined);
    }
    let existing: Vec<String> = existing.iter().filter(new).cloned().collect();
    let added = text::added_body(l, &new_names, &new_ids, &existing);
    (text::ADDED_TITLE.get(l), format!("{added}\n\n{joined}"))
}

/// The cause of a refused write, as shown.
fn refusal(error: &LibraryError) -> Message {
    match error {
        LibraryError::Definition(e) => Message::new(|l| text::definition_error(l, e)),
        other => untranslated(other),
    }
}

/// Edited text fields to a definition draft: the name normalized, extensions lower case without dots, numbers
/// empty or positive.
pub(super) fn apply_edit(
    mut draft: CustomSystemDraft,
    name: &str,
    extensions: &str,
    screenscraper: &str,
    igdb: &str,
) -> Result<CustomSystemDraft, Tr> {
    let number = |raw: &str| -> Result<Option<u32>, Tr> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(None);
        }
        raw.parse::<u32>()
            .map(Some)
            .map_err(|_| text::EDIT_NUMBER_INVALID)
    };
    draft.screenscraper = number(screenscraper)?;
    draft.igdb = number(igdb)?;
    draft.name = normalize_name(name);
    let disc = draft.is_disc();
    let mut list: Vec<String> = Vec::new();
    for ext in extensions.split([',', ';', ' ']) {
        let ext = ext.trim().trim_start_matches('.').to_lowercase();
        if !ext.is_empty() && !list.contains(&ext) {
            list.push(ext);
        }
    }
    let cd = |e: &String| CUSTOM_DISC_EXTENSIONS.contains(&e.as_str());
    if disc && !list.iter().all(cd) {
        return Err(text::EDIT_CD_EXTENSIONS_ONLY);
    }
    if !disc && !list.is_empty() && list.iter().all(cd) {
        return Err(text::EDIT_CARTRIDGE_EXTENSIONS_ONLY);
    }
    draft.extensions = list;
    if draft.cores.is_empty() {
        return Err(text::EDIT_NO_CORE);
    }
    Ok(draft)
}

/// The extensions of `reported` that suit the kind of the machine.
fn recalculated(disc: bool, computer: bool, reported: &[String]) -> Vec<String> {
    if disc {
        emu_library::disc_extensions(reported)
    } else if computer {
        emu_library::computer_extensions(reported)
    } else {
        emu_library::cartridge_extensions(reported)
    }
}

/// What the search of the database of one machine just added found.
struct Searched {
    id: String,
    name: String,
    database: String,
    result: Result<Vec<FoundDat>, Message>,
}

/// What the page shows, read from the disk when it opens and after each action (not at every frame).
pub(super) struct View {
    pub(super) load: CatalogLoad,
    pub(super) summary: ProblemSummary,
    pub(super) retired: Vec<RetiredRow>,
    /// A switch whose end keeps failing (banner, « Retirer ce système et terminer la bascule »).
    pub(super) end_due: Option<EndDue>,
}

/// What happens once a due publication of the catalog has gone through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::library) enum AfterPublish {
    /// Systems were added: their folders, a scan, the notice.
    Added {
        names: Vec<String>,
        ids: Vec<String>,
        /// Folders `roms/<id>/` that were already there (their files are scanned).
        existing: Vec<String>,
        /// Name of the core that joined the arcade machine, already there.
        joined: Option<String>,
    },
    /// A switch ended (or was undone): the library is scanned again under the new catalog.
    Rescan,
    /// The definitions now list the DAT sources of the searches: import the files they saved (no request).
    ImportDats(Vec<FoundDatabase>),
}

/// Confirmation and information dialogs of the custom systems.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Confirm {
    Delete {
        id: String,
        name: String,
    },
    /// Same id as an official system, other database: the deletion forgets the games first.
    DeleteUncertain {
        id: String,
        name: String,
        official: String,
    },
    /// Games remain under `roms/<id>/`: listed, nothing is done.
    Blocked {
        id: String,
        files: Vec<String>,
        more: bool,
    },
    Forget {
        id: String,
    },
    /// A system was added.
    Added {
        names: Vec<String>,
        ids: Vec<String>,
        existing: Vec<String>,
        joined: Option<String>,
    },
}

enum EditJob {
    /// Extensions read again from the core.
    Recalc(Job<Result<Vec<String>, Message>>),
    /// DAT sources found for the database name.
    Search(Job<Result<Vec<FoundDat>, Message>>),
}

pub(super) struct Edit {
    pub(super) draft: CustomSystemDraft,
    pub(super) name: String,
    pub(super) extensions: String,
    screenscraper: String,
    pub(super) igdb: String,
    /// BIOS files the cores announce, plus those already ignored: « ne plus avertir ».
    firmware: Vec<String>,
    pub(super) error: Option<Message>,
    focus: bool,
    job: Option<EditJob>,
    /// The nature the definition on the disk has.
    was_computer: bool,
    /// The box « this is a computer » is shown: neither a CD, the arcade machine nor a game engine.
    boxed: bool,
    /// The `.info` of the first core lists `img`.
    reads_img: bool,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) view: Option<View>,
    /// A publication of the catalog is due: asked again at every frame until no scan or tidying pins it.
    publish_due: bool,
    after: Vec<AfterPublish>,
    /// A scan is to be started as soon as the end of the previous one is seen: its thread lets go of the catalog before.
    scan_due: bool,
    /// The arcade lists are to be downloaded as soon as no other download of DATs runs.
    lists_due: bool,
    pub(super) edit: Option<Edit>,
    /// The databases of the CD machines just added, searched without being asked: one search per addition, read in
    /// that order. The names of the machines come with it: a task that dies gives nothing back.
    searches: Vec<(Vec<String>, Job<Vec<Searched>>)>,
    /// What they did not find, said once all are over: the scans and the imports in between have lines of their own.
    search_failures: Vec<Message>,
    /// Installations of an import the user gave up, until they end.
    ending_installs: Vec<Job<InstallResult>>,
    /// Tests: the export and the import choose in the built-in browser, opened here.
    pub(super) browse_from: Option<PathBuf>,
}

enum Action {
    Switch(String),
    RemoveAndEnd(String),
    Edit(String),
    Import,
    Export(String),
    Delete(String),
    Restore(String),
    Forget(String),
    OpenFolder,
}

fn now_unix() -> u64 {
    u64::try_from(super::now_unix()).unwrap_or(0)
}

impl LibraryUi {
    /// Re-reads the definitions and the retired ones from the disk.
    pub(super) fn refresh_custom_systems(&mut self) {
        let load = Catalog::load(&self.dirs.custom_systems);
        let summary = summarize_problems(&load.problems);
        let retired = retired_rows(retired_customs(&self.dirs.custom_systems), &load.catalog);
        let end_due = self.read_end_due();
        self.custom_systems.view = Some(View {
            load,
            summary,
            retired,
            end_due,
        });
    }

    /// The switch whose end is due, read from the journals (none without a library or a tidy journal folder).
    fn read_end_due(&self) -> Option<EndDue> {
        if !self.dirs.tidy_journals.is_dir() {
            return None;
        }
        let db = self.db.as_ref()?;
        let options = TidyOptions::new(&self.dirs.root, &self.dirs.tidy_journals)
            .ok()?
            .with_systems_dir(&self.dirs.custom_systems);
        super::tidy::switch::read_end_due(db, &options, &self.dirs)
    }

    /// « Retirer ce système et terminer la bascule »: the definition in the way is retired (`Removed`, never deleted,
    /// restorable later), then the end of the switch is run again at once.
    pub(super) fn remove_and_end_switch(&mut self, ctx: &egui::Context, id: &str) {
        if self.capture || self.library_busy() {
            return;
        }
        let Some(due) = self
            .custom_systems
            .view
            .as_ref()
            .and_then(|v| v.end_due.clone())
        else {
            return;
        };
        if due.switch.custom_id != id || due.block != EndBlock::PlaceTaken {
            return;
        }
        if let Err(e) = retire_custom(
            &self.dirs.custom_systems,
            id,
            Retirement::Removed,
            now_unix(),
        ) {
            self.set_status(
                Message::new(|l| text::custom_write_failed(l, &e.to_string())),
                Level::Warn,
            );
            return;
        }
        // Published whatever the end does: the definition is gone from the catalog even if the end fails or is refused.
        self.request_catalog_publication(None);
        self.start_end_run(ctx);
    }

    /// A definition was written, retired or restored (or « Recalculer »): the catalog is published as soon as no
    /// scan or tidying reads it, and `after` runs then.
    pub(super) fn request_catalog_publication(&mut self, after: Option<AfterPublish>) {
        self.custom_systems.publish_due = true;
        self.custom_systems.after.extend(after);
        self.refresh_custom_systems();
    }

    /// The switch proposals of the catalog load that the user did not close in this session (the banner).
    pub(super) fn visible_switch_proposals(&self) -> Vec<SwitchProposal> {
        self.custom_systems
            .view
            .as_ref()
            .map(|v| {
                v.load
                    .pending_switches
                    .iter()
                    .filter(|p| !self.tidy.dismissed.contains(&p.custom_id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn publication_waits(&self) -> bool {
        self.custom_systems.publish_due
    }

    /// Once per frame: publishes a due catalog when nothing pins it, then refreshes what depends on it.
    pub(super) fn poll_catalog_publication(&mut self, ctx: &egui::Context) {
        self.start_due_lists(ctx);
        self.start_due_scan(ctx);
        if !self.custom_systems.publish_due {
            return;
        }
        // A unit test never publishes the catalog of the process unasked: it calls `publish_if_due` itself, in a
        // process of its own.
        if cfg!(test) {
            return;
        }
        self.publish_if_due(ctx);
    }

    pub(super) fn publish_if_due(&mut self, ctx: &egui::Context) {
        if !self.custom_systems.publish_due {
            return;
        }
        let Some(load) = crate::try_publish_catalog(&self.dirs) else {
            return;
        };
        self.custom_systems.publish_due = false;
        drop(load);
        self.cores.set_preferences(&self.config.cores);
        self.forget_firmware_banner();
        if let Some(system) = self.filter.system.clone()
            && emu_library::system(&system).is_none()
        {
            self.filter.system = None;
        }
        self.reload_games();
        self.refresh_settings_cache();
        for after in std::mem::take(&mut self.custom_systems.after) {
            self.after_publication(after, ctx);
        }
        self.start_due_scan(ctx);
    }

    fn start_due_scan(&mut self, ctx: &egui::Context) {
        if self.scan.is_none() && std::mem::take(&mut self.custom_systems.scan_due) {
            self.start_scan(ctx);
        }
    }

    fn after_publication(&mut self, after: AfterPublish, ctx: &egui::Context) {
        match after {
            AfterPublish::Rescan => self.custom_systems.scan_due = true,
            AfterPublish::ImportDats(found) => self.start_found_dats_import(ctx, found),
            AfterPublish::Added {
                names,
                ids,
                existing,
                joined,
            } => {
                let roms = self.dirs.root.join("roms");
                if let Err(e) = emu_library::create_system_folders(&roms) {
                    tracing::warn!("system folders not created: {e}");
                }
                self.custom_systems.scan_due = true;
                self.start_added_search(ctx, &ids);
                let catalog = Catalog::load(&self.dirs.custom_systems).catalog;
                let arcade = |id: &String| catalog.system(id).is_some_and(SystemInfo::is_arcade);
                if ids.iter().any(arcade) {
                    self.update_arcade_lists(ctx);
                }
                self.open_dialog(Dialog::CustomSystems(Confirm::Added {
                    names,
                    ids,
                    existing,
                    joined,
                }));
            }
        }
    }

    /// Both lists, at once or after the download of DATs in progress.
    fn update_arcade_lists(&mut self, ctx: &egui::Context) {
        self.custom_systems.lists_due = true;
        self.start_due_lists(ctx);
    }

    fn start_due_lists(&mut self, ctx: &egui::Context) {
        if !self.custom_systems.lists_due
            || self.dat_download.is_some()
            || self.capture
            || self.db.is_none()
        {
            return;
        }
        self.custom_systems.lists_due = false;
        self.lists_running = true;
        self.dat_progress = None;
        self.dat_download = Some(spawn_list_download(
            self.dirs.arcade_lists(),
            self.dat_base_url.clone(),
            self.dat_http.clone(),
            notify(ctx),
        ));
    }

    /// The files of the search are on the disk: imported at once, or by the next DAT update when one is running.
    /// A CD is read when it is scanned: its machine asks for a new scan, which waits for the end of the import.
    fn start_found_dats_import(&mut self, ctx: &egui::Context, found: Vec<FoundDatabase>) {
        // Only another writer of the DATs: a search in progress is not one.
        if self.dat.is_some() || self.dat_download.is_some() {
            self.set_status(text::SEARCH_IMPORT_LATER, Level::Info);
            return;
        }
        if self.capture || self.db.is_none() {
            return;
        }
        let disc = found
            .iter()
            .any(|f| emu_library::system(&f.id).is_some_and(|s| s.disc));
        self.dat_progress = None;
        self.dat_download = Some(super::worker::spawn_found_dats_import(
            self.dirs.library_db.clone(),
            self.dirs.database.clone(),
            found,
            notify(ctx),
        ));
        if disc {
            self.request_catalog_publication(Some(AfterPublish::Rescan));
        }
    }

    /// Looks for the database of the CD machines among `ids`, one request each.
    fn start_added_search(&mut self, ctx: &egui::Context, ids: &[String]) {
        if self.capture {
            return;
        }
        let catalog = Catalog::load(&self.dirs.custom_systems).catalog;
        let machines: Vec<(String, String, String)> = ids
            .iter()
            .filter_map(|id| {
                let draft = CustomSystemDraft::from_custom(&catalog, id)?;
                let database = draft.database.clone().filter(|_| draft.is_disc())?;
                Some((draft.id, draft.name, database))
            })
            .collect();
        if machines.is_empty() {
            return;
        }
        let dest = self.dirs.database.clone();
        let base = self.dat_base_url.clone();
        let http = self.dat_http.clone();
        let names = machines.iter().map(|(_, name, _)| name.clone()).collect();
        let job = Job::spawn("dat-search-added", notify(ctx), move |_, cancel| {
            let client = emu_assets::http::HttpClient::new(http).map_err(|e| untranslated(&e));
            machines
                .into_iter()
                .map(|(id, name, database)| {
                    let result = client.as_ref().map_err(Clone::clone).and_then(|client| {
                        let sources = search_sources(true);
                        search_dats_from(client, &base, &dest, &database, sources, &|| {
                            cancel.is_cancelled()
                        })
                    });
                    Searched {
                        id,
                        name,
                        database,
                        result,
                    }
                })
                .collect()
        });
        self.custom_systems.searches.push((names, job));
    }

    /// For the tests: a search whose task ends without a result.
    pub(super) fn start_dying_search(&mut self, name: &str) {
        let job = Job::spawn("dying", std::sync::Arc::new(|| {}), |_, _| {
            std::panic::resume_unwind(Box::new(()))
        });
        let names = vec![name.to_owned()];
        self.custom_systems.searches.push((names, job));
    }

    /// The result of the oldest [`Self::start_added_search`]. It waits for the end of the scan of the addition, whose
    /// summary would cover its line, and for the import of the one before: only one runs at a time.
    fn poll_added_search(&mut self) {
        if self.scan.is_some()
            || self.publication_waits()
            || self.dat.is_some()
            || self.dat_download.is_some()
        {
            return;
        }
        let Some((_, job)) = self.custom_systems.searches.first_mut() else {
            let failures = std::mem::take(&mut self.custom_systems.search_failures);
            if !failures.is_empty() {
                let all = |l| {
                    let lines: Vec<&str> = failures.iter().map(|m| m.shown(l)).collect();
                    lines.join(" ")
                };
                self.set_status(Message::new(all), Level::Warn);
            }
            return;
        };
        let done = job.poll().into_iter().find_map(|e| match e {
            JobEvent::Done(searched) => Some(searched),
            JobEvent::Progress(_) => None,
        });
        if done.is_none() && !job.is_finished() {
            return;
        }
        let (names, _) = self.custom_systems.searches.remove(0);
        if done.is_none() {
            for name in &names {
                self.custom_systems.search_failures.push(Message::new(|l| {
                    text::added_database_failed(l, name, text::TASK_INTERRUPTED.get(l))
                }));
            }
        }
        let mut found = Vec::new();
        for searched in done.unwrap_or_default() {
            let Searched {
                id,
                name,
                database,
                result,
            } = searched;
            match result {
                Ok(files) if files.is_empty() => self
                    .custom_systems
                    .search_failures
                    .push(Message::new(|l| text::added_database_not_found(l, &name))),
                Ok(_) if self.database_changed(&id, &database) => self
                    .custom_systems
                    .search_failures
                    .push(Message::new(|l| text::added_database_changed(l, &name))),
                Ok(files) => {
                    let sources: Vec<DatSource> = files.iter().map(|f| f.0).collect();
                    if self.list_sources(&id, &sources) {
                        self.set_status(
                            Message::new(|l| text::added_database_found(l, &name)),
                            Level::Info,
                        );
                        found.push(FoundDatabase {
                            id,
                            database,
                            found: files,
                        });
                    }
                }
                Err(why) => self.custom_systems.search_failures.push(Message::new(|l| {
                    text::added_database_failed(l, &name, why.shown(l))
                })),
            }
        }
        if !found.is_empty() {
            self.request_catalog_publication(Some(AfterPublish::ImportDats(found)));
        }
    }

    /// The machine `id` is still there, under another database name than the one searched.
    fn database_changed(&self, id: &str, searched: &str) -> bool {
        let catalog = Catalog::load(&self.dirs.custom_systems).catalog;
        CustomSystemDraft::from_custom(&catalog, id)
            .is_some_and(|draft| draft.database.as_deref() != Some(searched))
    }

    /// Writes `sources` in the definition of `id`, as it is on the disk now. `false`: nothing was written.
    fn list_sources(&mut self, id: &str, sources: &[DatSource]) -> bool {
        let catalog = Catalog::load(&self.dirs.custom_systems).catalog;
        // Removed since the search started.
        let Some(mut draft) = CustomSystemDraft::from_custom(&catalog, id) else {
            return false;
        };
        if !self.switch_allows(id) {
            return false;
        }
        draft.dats = sources.to_vec();
        if let Err(e) = write_custom(&self.dirs.custom_systems, &draft, &catalog) {
            let e = e.to_string();
            self.set_status(
                Message::new(|l| text::custom_write_failed(l, &e)),
                Level::Warn,
            );
            return false;
        }
        // An open form would otherwise write its old list back.
        if let Some(edit) = &mut self.custom_systems.edit
            && edit.draft.id == id
        {
            edit.draft.dats = draft.dats;
        }
        true
    }

    /// A DAT update or import is running, or the search / its publication has not ended: a test waits for it.
    pub(super) fn dat_work_pending(&self) -> bool {
        self.dat.is_some()
            || self.dat_download.is_some()
            || self.publication_waits()
            || self.custom_systems.lists_due
            || self.custom_systems.scan_due
            || !self.custom_systems.searches.is_empty()
            || !self.custom_systems.search_failures.is_empty()
            || self
                .custom_systems
                .edit
                .as_ref()
                .is_some_and(|e| e.job.is_some())
    }

    /// Writes the definitions of a system the user added from the cores screen (ADR 0025 §9). The catalog is
    /// published later (`poll_catalog_publication`), then the folders, the scan and the notice follow.
    pub(super) fn add_custom_systems(&mut self, drafts: Vec<CustomSystemDraft>) {
        if self.capture {
            return;
        }
        let catalog = Catalog::load(&self.dirs.custom_systems).catalog;
        // Every id is checked before the first file is written: a refusal leaves nothing half done.
        if !drafts.iter().all(|draft| self.switch_allows(&draft.id)) {
            return;
        }
        // The cores of the arcade machine as it is, to tell the one that joins it.
        let arcade_cores = catalog
            .custom(ARCADE_ID)
            .filter(|_| catalog.system(ARCADE_ID).is_some_and(SystemInfo::is_arcade))
            .map(|machine| machine.cores.clone());
        let mut joined = None;
        let (mut names, mut ids, mut failure) = (Vec::new(), Vec::new(), None);
        for draft in drafts {
            match write_custom(&self.dirs.custom_systems, &draft, &catalog) {
                Ok(_) => {
                    if draft.id == ARCADE_ID
                        && let Some(before) = &arcade_cores
                    {
                        let new = draft.cores.iter().find(|c| !before.contains(c));
                        joined = new.map(|c| self.core_name(c));
                    }
                    names.push(draft.name);
                    ids.push(draft.id);
                }
                Err(e) => failure = failure.or(Some(refusal(&e))),
            }
        }
        if let Some(e) = failure {
            self.set_status(
                Message::new(|l| text::add_failed(l, e.shown(l))),
                Level::Warn,
            );
        }
        if !ids.is_empty() {
            let roms = self.dirs.root.join("roms");
            let existing = ids
                .iter()
                .filter(|id| roms.join(id).exists())
                .cloned()
                .collect();
            self.request_catalog_publication(Some(AfterPublish::Added {
                names,
                ids,
                existing,
                joined,
            }));
        }
    }

    /// The name of a core as its `.info` gives it, else its id.
    pub(super) fn core_name(&self, id: &str) -> String {
        let info = self
            .cores
            .manager()
            .zip(CoreId::new(id))
            .and_then(|(manager, id)| manager.info(&id));
        info.map_or_else(|| id.to_owned(), |info| info.display_name)
    }

    /// A line to say once the scans and the imports that follow are over, so that they do not cover it.
    pub(super) fn hold_warning(&mut self, line: Message) {
        self.custom_systems.search_failures.push(line);
    }

    /// `true` when no switch journal blocks the definition `id`; otherwise the refusal is on the status line.
    pub(super) fn switch_allows(&mut self, id: &str) -> bool {
        // `TidyOptions` needs an existing folder as its root; only the journal folder is read here.
        let open = TidyOptions::new(&self.dirs.root, &self.dirs.tidy_journals)
            .and_then(|options| open_switch(&options));
        match switch_refusal(open, id) {
            None => true,
            Some(message) => {
                self.set_status(message, Level::Warn);
                false
            }
        }
    }

    /// Scan, tidying or a DAT task is writing the base, or an archive is being read: forgetting games waits for its end.
    fn library_busy(&mut self) -> bool {
        let busy = self.scan.is_some()
            || self.tidy.busy()
            || self.preparing()
            || self.dat.is_some()
            || self.dat_download.is_some();
        if busy {
            self.set_status(text::CUSTOM_BUSY_TASK, Level::Warn);
        }
        busy
    }

    pub(super) fn can_forget_retired(&self, id: &str) -> bool {
        self.custom_systems
            .view
            .as_ref()
            .and_then(|v| v.retired.iter().find(|r| r.retired.id == id))
            .is_some_and(|r| r.can_forget)
    }

    /// For the tests: `(id, can_restore, can_forget)` of every retired definition.
    pub(super) fn retired_buttons(&self) -> Vec<(String, bool, bool)> {
        self.custom_systems
            .view
            .as_ref()
            .map_or_else(Vec::new, |v| {
                v.retired
                    .iter()
                    .map(|r| (r.retired.id.clone(), r.can_restore, r.can_forget))
                    .collect()
            })
    }

    /// For the tests: the problem lines and the files grouped under the « N définitions ignorées » line.
    pub(super) fn problem_lines(&self) -> (Vec<String>, Vec<String>) {
        let l = self.config.language();
        self.custom_systems
            .view
            .as_ref()
            .map_or_else(Default::default, |v| {
                (
                    v.summary
                        .lines
                        .iter()
                        .map(|m| m.shown(l).to_owned())
                        .collect(),
                    v.summary.too_many.clone(),
                )
            })
    }

    fn custom_name(&self, id: &str) -> String {
        self.custom_systems
            .view
            .as_ref()
            .and_then(|v| v.load.catalog.system(id))
            .map_or_else(|| id.to_owned(), |s| s.name.clone())
    }

    pub(super) fn ask_delete(&mut self, id: &str) {
        if self.capture || !self.switch_allows(id) {
            return;
        }
        let Some(view) = &self.custom_systems.view else {
            return;
        };
        let name = self.custom_name(id);
        let confirm = match delete_kind(&view.load.pending_switches, id) {
            DeleteKind::Plain => Confirm::Delete {
                id: id.to_owned(),
                name,
            },
            DeleteKind::Uncertain { official } => Confirm::DeleteUncertain {
                id: id.to_owned(),
                name,
                official,
            },
        };
        self.open_dialog(Dialog::CustomSystems(confirm));
    }

    /// Retires the definition (never deletes it): the games stay in the base, hidden.
    fn delete_custom(&mut self, id: &str, name: &str) {
        if !self.switch_allows(id) {
            return;
        }
        match retire_custom(
            &self.dirs.custom_systems,
            id,
            Retirement::Removed,
            now_unix(),
        ) {
            Ok(_) => {
                self.set_status(Message::new(|l| text::custom_deleted(l, name)), Level::Info);
                self.request_catalog_publication(None);
            }
            Err(e) => self.set_status(
                Message::new(|l| text::custom_write_failed(l, &e.to_string())),
                Level::Warn,
            ),
        }
    }

    /// Uncertain conflict: refused while games remain under `roms/<id>/`; otherwise forgets the rows the
    /// definition claims (the official system's own are kept), then retires it.
    fn delete_uncertain(&mut self, id: &str, name: &str) {
        if self.library_busy() || !self.switch_allows(id) {
            return;
        }
        let Some(view) = &self.custom_systems.view else {
            return;
        };
        let roms = self.dirs.root.join("roms");
        if let Err((files, more)) =
            uncertain_delete_check(&roms, &view.load.catalog, id, GAMES_LISTED)
        {
            self.open_dialog(Dialog::CustomSystems(Confirm::Blocked {
                id: id.to_owned(),
                files,
                more,
            }));
            return;
        }
        let catalog = &view.load.catalog;
        let Some(db) = self.db.as_mut() else {
            self.set_status(text::CUSTOM_NO_LIBRARY, Level::Warn);
            return;
        };
        if let Err(e) = db.forget_system(id, ForgetDats::Keep, ForgetScope::ClaimedBy(catalog)) {
            self.set_status(
                Message::new(|l| text::custom_write_failed(l, &e.to_string())),
                Level::Warn,
            );
            return;
        }
        self.delete_custom(id, name);
    }

    pub(super) fn restore_custom_system(&mut self, id: &str) {
        if self.capture || !self.switch_allows(id) {
            return;
        }
        let Some(view) = &self.custom_systems.view else {
            return;
        };
        let Some(row) = view
            .retired
            .iter()
            .find(|r| r.retired.id == id && r.can_restore)
        else {
            return;
        };
        match restore_custom(
            &self.dirs.custom_systems,
            &row.retired.file,
            &view.load.catalog,
        ) {
            Ok(_) => {
                self.set_status(Message::new(|l| text::custom_restored(l, id)), Level::Info);
                self.request_catalog_publication(None);
            }
            Err(e) => self.set_status(
                Message::new(|l| text::custom_write_failed(l, &e.to_string())),
                Level::Warn,
            ),
        }
    }

    fn forget_retired(&mut self, id: &str) {
        if !self.switch_allows(id) || self.library_busy() {
            return;
        }
        if !self.can_forget_retired(id) {
            return;
        }
        // Read again: an id that became active since the page was drawn must not lose its own games.
        let catalog = Catalog::load(&self.dirs.custom_systems).catalog;
        let (dats, scope) = forget_plan(&catalog, id);
        let Some(db) = self.db.as_mut() else {
            self.set_status(text::CUSTOM_NO_LIBRARY, Level::Warn);
            return;
        };
        match db.forget_system(id, dats, scope) {
            Ok(()) => {
                self.set_status(Message::new(|l| text::custom_forgotten(l, id)), Level::Info);
                self.reload_games();
                self.refresh_custom_systems();
            }
            Err(e) => self.set_status(
                Message::new(|l| text::custom_write_failed(l, &e.to_string())),
                Level::Warn,
            ),
        }
    }

    pub(super) fn open_edit(&mut self, id: &str) {
        if self.capture || !self.switch_allows(id) {
            return;
        }
        let Some(view) = &self.custom_systems.view else {
            return;
        };
        let Some(draft) = CustomSystemDraft::from_custom(&view.load.catalog, id) else {
            return;
        };
        let mut firmware: Vec<String> = Vec::new();
        let mut engine = false;
        let mut reads_img = false;
        if let Some(manager) = self.cores.manager() {
            for core in &draft.cores {
                if let Some(info) = CoreId::new(core).and_then(|c| manager.info(&c)) {
                    engine |= info.is_game_engine();
                    // « Recalculer » asks the first core.
                    reads_img |= draft.cores.first() == Some(core)
                        && info
                            .extensions
                            .iter()
                            .any(|e| e.eq_ignore_ascii_case("img"));
                    for file in &info.firmware {
                        if !firmware.contains(&file.path) {
                            firmware.push(file.path.clone());
                        }
                    }
                }
            }
        }
        for ignored in &draft.ignored_firmware {
            if !firmware.contains(ignored) {
                firmware.push(ignored.clone());
            }
        }
        // A computer written by hand for a game engine keeps its box, to be unticked.
        let boxed = !draft.is_arcade() && !draft.is_disc() && (draft.computer || !engine);
        self.custom_systems.edit = Some(Edit {
            was_computer: draft.computer,
            boxed,
            reads_img,
            name: draft.name.clone(),
            extensions: draft.extensions.join(", "),
            screenscraper: draft
                .screenscraper
                .map(|n| n.to_string())
                .unwrap_or_default(),
            igdb: draft.igdb.map(|n| n.to_string()).unwrap_or_default(),
            draft,
            firmware,
            error: None,
            focus: true,
            job: None,
        });
    }

    /// « Enregistrer » of the edit form: validated, written, published.
    pub(super) fn save_edit(&mut self, then: Option<AfterPublish>) {
        let Some(edit) = &mut self.custom_systems.edit else {
            return;
        };
        let id = edit.draft.id.clone();
        let built = apply_edit(
            edit.draft.clone(),
            &edit.name,
            &edit.extensions,
            &edit.screenscraper,
            &edit.igdb,
        );
        let was_computer = edit.was_computer;
        let draft = match built {
            Ok(mut draft) => {
                // Only a computer takes the images of hard disks.
                if was_computer && !draft.computer {
                    draft.extensions.retain(|e| e != "img");
                }
                draft
            }
            Err(message) => {
                edit.error = Some(message.into());
                return;
            }
        };
        if !self.switch_allows(&id) {
            return;
        }
        let Some(view) = &self.custom_systems.view else {
            return;
        };
        // Deleted while the form was open (a job of the form can end later): never written again.
        if view.load.catalog.custom(&id).is_none() {
            if let Some(edit) = &mut self.custom_systems.edit {
                edit.error = Some(text::EDIT_DEFINITION_GONE.into());
            }
            return;
        }
        let written = validate_custom(&draft, &view.load.catalog, false)
            .map_err(LibraryError::Definition)
            .and_then(|()| write_custom(&self.dirs.custom_systems, &draft, &view.load.catalog));
        match written {
            Ok(_) => {
                self.set_status(
                    Message::new(|l| text::custom_saved(l, &draft.name)),
                    Level::Info,
                );
                self.custom_systems.edit = None;
                self.request_catalog_publication(then);
            }
            Err(e) => {
                let cause = refusal(&e);
                let error =
                    self.for_user(&Message::new(|l| text::edit_validation(l, cause.shown(l))));
                if let Some(edit) = &mut self.custom_systems.edit {
                    edit.error = Some(error);
                }
            }
        }
    }

    // ---- jobs of the edit form ---------------------------------------------------------------------------

    /// « Recalculer depuis le core »: the extensions the installed core reports (a probe in a child process).
    fn start_recalc(&mut self, ctx: &egui::Context) {
        let Some(edit) = &mut self.custom_systems.edit else {
            return;
        };
        let Some(manager) = self.cores.manager().cloned() else {
            edit.error = Some(text::RECALC_NEEDS_CORE.into());
            return;
        };
        let Some(core) = edit.draft.cores.first().and_then(|c| CoreId::new(c)) else {
            return;
        };
        if !manager.installed().iter().any(|c| c.id == core) {
            edit.error = Some(text::RECALC_NEEDS_CORE.into());
            return;
        }
        edit.error = None;
        let cache = self.dirs.cache_dir();
        let system_dir = self.dirs.system.clone();
        let disc = edit.draft.is_disc();
        let computer = edit.draft.computer;
        edit.job = Some(EditJob::Recalc(Job::spawn(
            "recalc",
            notify(ctx),
            move |_, cancel| {
                let path = manager.verified_path(&core).map_err(|e| untranslated(&e))?;
                let command =
                    crate::dry_run::DryRunCommand::current_exe().map_err(|e| untranslated(&e))?;
                let verdict =
                    crate::custom::probe_core(&command, &cache, &system_dir, &path, &|| {
                        cancel.is_cancelled()
                    });
                match crate::custom::probe_outcome(verdict) {
                    Ok(report) => Ok(recalculated(disc, computer, &report.extensions)),
                    Err(crate::custom::ProbeFailure::HardwareRender) => Err(Message::new(|l| {
                        cores_ui::text::hardware_render(l, core.as_str())
                    })),
                    Err(
                        crate::custom::ProbeFailure::NotRun(why)
                        | crate::custom::ProbeFailure::Failed(why),
                    ) => Err(why),
                    Err(crate::custom::ProbeFailure::Cancelled) => Err(untranslated(&"")),
                }
            },
        )));
    }

    /// « Chercher la base d'identification »: one request per source at most (ADR 0025 §9).
    pub(super) fn start_search(&mut self, ctx: &egui::Context) {
        let Some(edit) = &mut self.custom_systems.edit else {
            return;
        };
        let Some(database) = edit.draft.database.clone() else {
            return;
        };
        edit.error = None;
        let sources = search_sources(edit.draft.is_disc());
        let dest = self.dirs.database.clone();
        let base = self.dat_base_url.clone();
        let http = self.dat_http.clone();
        edit.job = Some(EditJob::Search(Job::spawn(
            "dat-search",
            notify(ctx),
            move |_, cancel| {
                let client =
                    emu_assets::http::HttpClient::new(http).map_err(|e| untranslated(&e))?;
                search_dats_from(&client, &base, &dest, &database, sources, &|| {
                    cancel.is_cancelled()
                })
            },
        )));
    }

    /// Once per frame: the result of a job of the edit form.
    pub(super) fn poll_custom_jobs(&mut self) {
        self.poll_added_search();
        self.poll_ending_installs();
        let Some(edit) = &mut self.custom_systems.edit else {
            return;
        };
        let Some(job) = &mut edit.job else {
            return;
        };
        let mut result = None;
        let (recalc, polled) = match job {
            EditJob::Recalc(job) => (
                true,
                job.poll()
                    .into_iter()
                    .find_map(|e| match e {
                        JobEvent::Done(r) => Some(r.map(Found::Extensions)),
                        JobEvent::Progress(_) => None,
                    })
                    .or_else(|| {
                        job.is_finished().then(|| {
                            Err(Message::new(|l| {
                                text::recalc_failed(l, text::TASK_INTERRUPTED.get(l))
                            }))
                        })
                    }),
            ),
            EditJob::Search(job) => (
                false,
                job.poll()
                    .into_iter()
                    .find_map(|e| match e {
                        JobEvent::Done(r) => Some(r.map(Found::Sources)),
                        JobEvent::Progress(_) => None,
                    })
                    .or_else(|| {
                        job.is_finished().then(|| {
                            Err(Message::new(|l| {
                                text::search_failed(l, text::TASK_INTERRUPTED.get(l))
                            }))
                        })
                    }),
            ),
        };
        if let Some(polled) = polled {
            result = Some((recalc, polled));
        }
        let Some((recalc, outcome)) = result else {
            return;
        };
        edit.job = None;
        match outcome {
            Ok(Found::Extensions(list)) => {
                edit.extensions = list.join(", ");
                let name = edit.name.clone();
                self.set_status(
                    Message::new(|l| text::recalc_done(l, &name, &list)),
                    Level::Info,
                );
            }
            Ok(Found::Sources(sources)) if sources.is_empty() => {
                self.set_status(text::SEARCH_NOT_FOUND, Level::Info);
            }
            Ok(Found::Sources(sources)) => {
                // The import needs the published definition listing the sources: the form is saved as it stands.
                edit.draft.dats = sources.iter().map(|s| s.0).collect();
                let ids: Vec<&str> = sources.iter().map(|s| s.0.id()).collect();
                let message = Message::new(|l| text::search_found(l, &ids));
                let id = edit.draft.id.clone();
                let database = edit.draft.database.clone().unwrap_or_default();
                self.save_edit(Some(AfterPublish::ImportDats(vec![FoundDatabase {
                    id,
                    database,
                    found: sources,
                }])));
                // Kept open (and its error shown) when the form could not be saved.
                if self.custom_systems.edit.is_none() {
                    self.set_status(message, Level::Info);
                }
            }
            // The user gave up (empty message): nothing to say.
            Err(message) if message.log().is_empty() => {}
            Err(message) => {
                let shown = if recalc {
                    Message::new(|l| text::recalc_failed(l, message.shown(l)))
                } else {
                    message
                };
                let shown = self.for_user(&shown);
                if let Some(edit) = &mut self.custom_systems.edit {
                    edit.error = Some(shown);
                }
            }
        }
    }

    // ---- the page --------------------------------------------------------------------------------------------

    pub(super) fn custom_systems_section(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let l = lang::of(ctx);
        self.section_title(ui, text::CUSTOM_SYSTEMS_TITLE.get(l), help_anchor::CUSTOM);
        weak(ui, text::CUSTOM_SYSTEMS_NOTE.get(l));
        if self.publication_waits() {
            weak(ui, text::CUSTOM_WAITING_PUBLICATION.get(l));
        }
        let Some(view) = &self.custom_systems.view else {
            return;
        };
        let mut action = None;
        let busy_edit = self.custom_systems.edit.is_some();
        // « Supprimer » waits for the search or the recalculation of the form: its result would write the definition
        // back.
        let editing = self
            .custom_systems
            .edit
            .as_ref()
            .is_some_and(|e| e.job.is_some());
        if ui
            .add_enabled(
                !busy_edit && !self.capture,
                Button::new(transfer_text::IMPORT.get(l)),
            )
            .clicked()
        {
            action = Some(Action::Import);
        }
        let rows: Vec<(String, String, Vec<String>)> = view
            .load
            .catalog
            .customs()
            .map(|c| {
                let name = view
                    .load
                    .catalog
                    .system(&c.id)
                    .map_or_else(|| c.id.clone(), |s| s.name.clone());
                (c.id.clone(), name, c.cores.clone())
            })
            .collect();
        if rows.is_empty() {
            weak(ui, text::CUSTOM_SYSTEMS_NONE.get(l));
        }
        let switches: Vec<String> = view
            .load
            .pending_switches
            .iter()
            .map(|p| p.custom_id.clone())
            .collect();
        let end_due = view.end_due.clone();
        if let Some(due) = &end_due {
            ui.colored_label(
                super::WARNING,
                tidy_text::switch_end_banner(
                    l,
                    &due.switch.custom_id,
                    due.block,
                    &due.retired_name,
                ),
            );
        }
        for (id, name, cores) in &rows {
            ui.horizontal_wrapped(|ui| {
                ui.label(text::custom_system_line(l, name, id, cores));
                if switches.contains(id)
                    && ui
                        .add_enabled(
                            !busy_edit && !self.capture,
                            Button::new(tidy_text::SWITCH_SETTINGS_BUTTON.get(l)),
                        )
                        .clicked()
                {
                    action = Some(Action::Switch(id.clone()));
                }
                if end_due
                    .as_ref()
                    .is_some_and(|d| d.switch.custom_id == *id && d.block == EndBlock::PlaceTaken)
                    && ui
                        .add_enabled(
                            !self.capture,
                            Button::new(tidy_text::SWITCH_REMOVE_AND_END.get(l)),
                        )
                        .clicked()
                {
                    action = Some(Action::RemoveAndEnd(id.clone()));
                }
                if ui
                    .add_enabled(
                        !busy_edit && !self.capture,
                        Button::new(text::CUSTOM_EDIT.get(l)),
                    )
                    .clicked()
                {
                    action = Some(Action::Edit(id.clone()));
                }
                if ui
                    .add_enabled(
                        !busy_edit && !self.capture,
                        Button::new(transfer_text::EXPORT.get(l)),
                    )
                    .clicked()
                {
                    action = Some(Action::Export(id.clone()));
                }
                if ui
                    .add_enabled(
                        !self.capture && !editing,
                        Button::new(text::CUSTOM_DELETE.get(l)),
                    )
                    .clicked()
                {
                    action = Some(Action::Delete(id.clone()));
                }
            });
        }
        if !view.summary.lines.is_empty() || !view.summary.too_many.is_empty() {
            ui.label(RichText::new(text::CUSTOM_PROBLEMS_TITLE.get(l)).strong());
            for line in &view.summary.lines {
                crate::copyable::message(ui, super::WARNING, line.shown(l));
            }
            if !view.summary.too_many.is_empty() {
                ui.colored_label(
                    super::WARNING,
                    text::too_many_definitions(
                        l,
                        view.summary.too_many.len(),
                        emu_library::MAX_DEFINITION_FILES,
                    ),
                );
                weak(ui, text::TOO_MANY_HINT.get(l));
                CollapsingHeader::new(text::TOO_MANY_LIST.get(l))
                    .id_salt("custom-too-many")
                    .default_open(false)
                    .show(ui, |ui| {
                        for name in &view.summary.too_many {
                            ui.label(RichText::new(name).monospace());
                        }
                    });
            }
        }
        if !view.retired.is_empty() {
            ui.label(RichText::new(text::CUSTOM_RETIRED_TITLE.get(l)).strong());
            for row in &view.retired {
                ui.horizontal_wrapped(|ui| {
                    let id = &row.retired.id;
                    match row.retired.why {
                        Retirement::Replaced => {
                            ui.label(text::retired_replaced_line(
                                l,
                                id,
                                row.replaced_by.as_deref(),
                            ));
                        }
                        _ => {
                            ui.label(text::retired_removed_line(l, id));
                        }
                    }
                    if row.retired.why == Retirement::Removed
                        && ui
                            .add_enabled(
                                row.can_restore && !self.capture,
                                Button::new(text::CUSTOM_RESTORE.get(l)),
                            )
                            .clicked()
                    {
                        action = Some(Action::Restore(id.clone()));
                    }
                    if row.can_forget
                        && ui
                            .add_enabled(!self.capture, Button::new(text::CUSTOM_FORGET.get(l)))
                            .clicked()
                    {
                        action = Some(Action::Forget(id.clone()));
                    }
                    if row.retired.why == Retirement::Replaced {
                        weak(ui, text::RETIRED_REPLACED_NOTE.get(l));
                    }
                });
            }
        }
        if ui.button(text::CUSTOM_OPEN_FOLDER.get(l)).clicked() {
            action = Some(Action::OpenFolder);
        }
        self.edit_form(ui, ctx);
        match action {
            Some(Action::Switch(id)) => self.start_switch(ctx, &id),
            Some(Action::RemoveAndEnd(id)) => self.remove_and_end_switch(ctx, &id),
            Some(Action::Edit(id)) => self.open_edit(&id),
            Some(Action::Import) => self.start_import(),
            Some(Action::Export(id)) => self.start_export(&id),
            Some(Action::Delete(id)) => self.ask_delete(&id),
            Some(Action::Restore(id)) => self.restore_custom_system(&id),
            Some(Action::Forget(id)) => {
                self.open_dialog(Dialog::CustomSystems(Confirm::Forget { id }));
            }
            Some(Action::OpenFolder) => {
                let dir = self.dirs.custom_systems.clone();
                if !self.capture {
                    let _ = std::fs::create_dir_all(&dir);
                }
                self.open_folder(dir);
            }
            None => {}
        }
    }

    fn edit_form(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let l = lang::of(ctx);
        let Some(edit) = &mut self.custom_systems.edit else {
            return;
        };
        enum Pick {
            Save,
            Cancel,
            Recalc,
            Search,
            Lists,
        }
        let mut pick = None;
        let working = edit.job.is_some();
        // Arcade: its extensions are fixed, and it has no database nor number.
        let arcade = edit.draft.is_arcade();
        let can_download = self.dat_download.is_none() && !self.capture;
        let escape = self.dialog.is_none() && ui.input(|i| i.key_pressed(Key::Escape));
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text::EDIT_TITLE.get(l)).strong());
            let focus = std::mem::take(&mut edit.focus);
            egui::Grid::new("custom-edit")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label(text::EDIT_NAME.get(l));
                    let first = ui.add(TextEdit::singleline(&mut edit.name).desired_width(320.0));
                    if focus {
                        first.request_focus();
                    }
                    ui.end_row();
                    if !arcade {
                        ui.label(text::EDIT_EXTENSIONS.get(l));
                        ui.add(TextEdit::singleline(&mut edit.extensions).desired_width(320.0));
                        ui.end_row();
                        ui.label(text::EDIT_SCREENSCRAPER.get(l));
                        ui.add(TextEdit::singleline(&mut edit.screenscraper).desired_width(120.0));
                        ui.end_row();
                        ui.label(text::EDIT_IGDB.get(l));
                        ui.add(TextEdit::singleline(&mut edit.igdb).desired_width(120.0));
                        ui.end_row();
                    }
                });
            if edit.boxed {
                let label = cores_ui::text::COMPUTER_BOX.get(l);
                // Not under a job: its answer depends on the nature of the machine.
                ui.add_enabled(
                    !working,
                    egui::Checkbox::new(&mut edit.draft.computer, label),
                );
                // `edit.draft` holds the extensions of the disk until « Enregistrer ».
                let before = CustomSystemDraft {
                    computer: edit.was_computer,
                    ..edit.draft.clone()
                };
                if let Some(change) = nature_change(&before, edit.draft.computer) {
                    draw_nature_warning(ui, l, change);
                    if change.computer && edit.reads_img && !lists_img(&edit.extensions) {
                        ui.colored_label(super::WARNING, text::NATURE_OFFERS_IMG.get(l));
                    }
                }
            }
            ui.label(text::EDIT_CORES.get(l));
            let count = edit.draft.cores.len();
            let mut swap = None;
            let mut remove = None;
            for (i, core) in edit.draft.cores.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(core).monospace());
                    if ui
                        .add_enabled(i > 0, Button::new(text::EDIT_UP.get(l)))
                        .clicked()
                    {
                        swap = Some((i - 1, i));
                    }
                    if ui
                        .add_enabled(i + 1 < count, Button::new(text::EDIT_DOWN.get(l)))
                        .clicked()
                    {
                        swap = Some((i, i + 1));
                    }
                    if ui
                        .add_enabled(count > 1, Button::new(text::EDIT_REMOVE_CORE.get(l)))
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
            }
            if let Some((a, b)) = swap {
                edit.draft.cores.swap(a, b);
            }
            if let Some(i) = remove {
                edit.draft.cores.remove(i);
            }
            if !edit.firmware.is_empty() {
                ui.label(text::EDIT_FIRMWARE.get(l));
                for file in &edit.firmware {
                    let mut ignored = edit.draft.ignored_firmware.contains(file);
                    if ui
                        .checkbox(&mut ignored, RichText::new(file).monospace())
                        .changed()
                    {
                        if ignored {
                            edit.draft.ignored_firmware.push(file.clone());
                        } else {
                            edit.draft.ignored_firmware.retain(|f| f != file);
                        }
                    }
                }
            }
            if edit.draft.database.is_none() && !arcade {
                weak(ui, text::EDIT_NO_DATABASE.get(l));
            }
            if let Some(error) = &edit.error {
                crate::copyable::message(ui, super::ERROR, error.shown(l));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!working, Button::new(text::EDIT_SAVE.get(l)))
                    .clicked()
                {
                    pick = Some(Pick::Save);
                }
                if ui.button(text::EDIT_CANCEL.get(l)).clicked() {
                    pick = Some(Pick::Cancel);
                }
                if arcade {
                    if ui
                        .add_enabled(can_download, Button::new(text::EDIT_UPDATE_LISTS.get(l)))
                        .clicked()
                    {
                        pick = Some(Pick::Lists);
                    }
                } else {
                    if ui
                        .add_enabled(!working, Button::new(text::EDIT_RECALC.get(l)))
                        .clicked()
                    {
                        pick = Some(Pick::Recalc);
                    }
                    if ui
                        .add_enabled(
                            !working && edit.draft.database.is_some(),
                            Button::new(text::EDIT_SEARCH_DAT.get(l)),
                        )
                        .clicked()
                    {
                        pick = Some(Pick::Search);
                    }
                }
                if working {
                    ui.spinner();
                    ui.label(match edit.job {
                        Some(EditJob::Recalc(_)) => text::RECALC_RUNNING.get(l),
                        _ => text::SEARCH_RUNNING.get(l),
                    });
                }
            });
        });
        if escape && pick.is_none() && !working {
            pick = Some(Pick::Cancel);
        }
        match pick {
            Some(Pick::Save) => self.save_edit(None),
            Some(Pick::Cancel) => self.custom_systems.edit = None,
            Some(Pick::Recalc) => self.start_recalc(ctx),
            Some(Pick::Search) => self.start_search(ctx),
            Some(Pick::Lists) => self.update_arcade_lists(ctx),
            None => {}
        }
    }

    /// Dialogs of [`Confirm`]. The safe choice has the focus: « Annuler », « OK ».
    pub(super) fn custom_systems_dialog(&mut self, ctx: &egui::Context) {
        let l = lang::of(ctx);
        let Some(Dialog::CustomSystems(confirm)) = &self.dialog else {
            return;
        };
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let focus = std::mem::take(&mut self.focus_dialog);
        let mut pick = escape.then_some(ConfirmPick::Cancel);
        egui::Modal::new(egui::Id::unique("library-custom-systems")).show(ctx, |ui| {
            ui.set_max_width(560.0);
            let (title, body, yes, cancel_label, folder) = match confirm {
                Confirm::Delete { name, .. } => (
                    text::CONFIRM_DELETE_TITLE.get(l),
                    text::confirm_delete_body(l, name),
                    Some(text::CONFIRM_DELETE_YES.get(l)),
                    text::CONFIRM_CANCEL.get(l),
                    false,
                ),
                Confirm::DeleteUncertain { name, official, .. } => (
                    text::CONFIRM_UNCERTAIN_TITLE.get(l),
                    text::confirm_uncertain_body(l, name, official),
                    Some(text::CONFIRM_UNCERTAIN_YES.get(l)),
                    text::CONFIRM_CANCEL.get(l),
                    false,
                ),
                Confirm::Blocked { id, files, more } => (
                    text::UNCERTAIN_GAMES_TITLE.get(l),
                    text::uncertain_games_body(l, id, files, *more),
                    None,
                    text::ADDED_OK.get(l),
                    true,
                ),
                Confirm::Forget { id } => (
                    text::CONFIRM_FORGET_TITLE.get(l),
                    text::confirm_forget_body(
                        l,
                        id,
                        self.custom_systems
                            .view
                            .as_ref()
                            .is_some_and(|v| v.load.catalog.system(id).is_some()),
                    ),
                    Some(text::CONFIRM_FORGET_YES.get(l)),
                    text::CONFIRM_CANCEL.get(l),
                    false,
                ),
                Confirm::Added {
                    names,
                    ids,
                    existing,
                    joined,
                } => {
                    let (title, body) = added_notice(l, names, ids, existing, joined.as_deref());
                    (title, body, None, text::ADDED_OK.get(l), true)
                }
            };
            ui.heading(title);
            ui.add(egui::Label::new(&body).selectable(true));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                // The safe choice first: it holds the focus.
                let cancel = ui.button(cancel_label);
                if focus {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    pick = Some(ConfirmPick::Cancel);
                }
                if folder && ui.button(text::OPEN_GAMES_FOLDER.get(l)).clicked() {
                    pick = Some(ConfirmPick::Folder);
                }
                if let Some(label) = yes
                    && ui.button(label).clicked()
                {
                    pick = Some(ConfirmPick::Yes);
                }
            });
        });
        if let Some(pick) = pick {
            self.resolve_confirm(pick);
        }
    }

    /// The answer to the open dialog of [`Confirm`].
    pub(super) fn resolve_confirm(&mut self, pick: ConfirmPick) {
        let Some(Dialog::CustomSystems(confirm)) = self.dialog.take() else {
            return;
        };
        self.focus = Some(super::Focus::Grid);
        match (confirm, pick) {
            (Confirm::Delete { id, name }, ConfirmPick::Yes) => self.delete_custom(&id, &name),
            (Confirm::DeleteUncertain { id, name, .. }, ConfirmPick::Yes) => {
                self.delete_uncertain(&id, &name);
            }
            (Confirm::Forget { id }, ConfirmPick::Yes) => self.forget_retired(&id),
            (Confirm::Blocked { id, .. }, ConfirmPick::Folder) => {
                self.open_folder(self.dirs.root.join("roms").join(id));
            }
            (Confirm::Added { ids, .. }, ConfirmPick::Folder) => {
                let roms = self.dirs.root.join("roms");
                match ids.as_slice() {
                    [only] => self.open_folder(roms.join(only)),
                    _ => self.open_folder(roms),
                }
            }
            _ => {}
        }
    }
}

/// The button pressed in a dialog of [`Confirm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConfirmPick {
    Yes,
    Cancel,
    Folder,
}

/// What a job of the edit form found.
enum Found {
    Extensions(Vec<String>),
    Sources(Vec<FoundDat>),
}

// ---- export and import of a machine (design 8.4 §7) ----------------------------------------------------------

/// An export or an import in progress: one dialog, from the choice of the place to the end.
pub(super) enum Transfer {
    Choosing(Picker, Purpose),
    /// The name of the file written.
    Writing(Job<Result<String, Message>>, Vec<LeftOut>),
    Exported {
        file: String,
        left_out: Vec<LeftOut>,
    },
    Reading(Job<Result<MachineFile, Message>>),
    /// The name of the machine that is already there.
    AskReplace(Import, String),
    /// By core with other options: the other machines that use it.
    AskSettings(Import, Vec<(String, String)>),
    AskCore(Import, CoreQuestion),
    Installing(
        Import,
        Job<InstallResult>,
        Option<emu_assets::http::Progress>,
    ),
    Failed(Tr, Message),
}

pub(super) enum Picker {
    Native(Receiver<Option<PathBuf>>),
    Browser(FileBrowser),
}

pub(super) enum Purpose {
    Export { id: String, machine: Exported },
    Import,
}

/// `Err(None)`: none of the cores exists for this system.
type InstallResult = Result<CoreId, Option<Message>>;

/// None of [`Import::cores`] is installed.
pub(super) struct CoreQuestion {
    /// One of them may exist for this system.
    can_install: bool,
    /// Cores the file adds to a machine already there: the installed ones, else all of them. The saves of its games
    /// are not theirs.
    others: Vec<String>,
    others_installed: bool,
    /// Why the last installation did not work.
    why: Option<Message>,
}

/// A file being imported, and what the user answered so far.
pub(super) struct Import {
    file: MachineFile,
    /// The machine was already there.
    replace: bool,
    keep: Keep,
    /// The machine replaced changes nature.
    nature_change: Option<NatureChange>,
    /// One of these is enough, and one of these is installed: those of the machine already there, which have its
    /// saves, else those of the file.
    cores: Vec<String>,
    /// Those of them emu-rust has not examined.
    unverified: Vec<String>,
    /// The one of them just installed: the user agreed.
    accepted: Option<CoreId>,
}

enum TransferPick {
    Close,
    /// The answer that goes on without changing anything of the user, or replaces the machine.
    Yes,
    TakeFile,
    WithoutCore,
    Place(PathBuf),
}

/// Files of the same name tried at most.
const MAX_EXPORT_NAMES: usize = 1000;

/// Writes `text` in `dir` under the first name nobody has, and gives this name.
fn write_export(dir: &Path, id: &str, text: &str) -> std::io::Result<String> {
    for n in 1..=MAX_EXPORT_NAMES {
        let name = if n == 1 {
            format!("{id}.emu-rust.toml")
        } else {
            format!("{id} ({n}).emu-rust.toml")
        };
        let path = dir.join(&name);
        // The name is taken by an empty file first: the atomic write would replace the file of someone else.
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => drop(file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
        return match write_atomic(&path, text.as_bytes(), FileMode::Default) {
            Ok(()) => Ok(name),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        };
    }
    Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
}

/// Name and cores of a definition that is not in the catalog, whatever else is wrong in it.
fn name_and_cores(file: &Path) -> Option<(Option<String>, Vec<String>)> {
    use std::io::Read as _;
    if !std::fs::symlink_metadata(file).ok()?.is_file() {
        return None;
    }
    let mut raw = String::new();
    std::fs::File::open(file)
        .ok()?
        .take(emu_library::MAX_DEFINITION_SIZE)
        .read_to_string(&mut raw)
        .ok()?;
    let table = parse_bounded_toml(&raw).ok()?;
    let name = table.get("system").and_then(|s| s.get("name")?.as_str());
    let cores = table.get("cores")?.get("list")?.as_array()?;
    let cores = cores.iter().filter_map(|c| c.as_str().map(str::to_owned));
    Some((name.map(str::to_owned), cores.collect()))
}

/// Reads and checks a file chosen by the user: a regular file, never more than the bound.
fn read_machine(path: &Path) -> Result<MachineFile, Message> {
    use std::io::Read as _;
    let failed = |e: std::io::Error| {
        let e = e.to_string();
        Message::new(|l| transfer_text::unreadable(l, &e))
    };
    let meta = std::fs::symlink_metadata(path).map_err(failed)?;
    if !meta.file_type().is_file() {
        return Err(transfer_text::NOT_A_FILE.into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        // A pipe put there since must not block the task.
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let opened = options.open(path).map_err(failed)?;
    if !opened.metadata().map_err(failed)?.is_file() {
        return Err(transfer_text::NOT_A_FILE.into());
    }
    let mut bytes = Vec::new();
    opened
        .take(transfer::MAX_FILE_SIZE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    transfer::parse(&bytes).map_err(|e: TransferError| transfer_text::refused_file(&e))
}

/// The first core of `cores` this system has, installed.
fn install_first(
    manager: &CoreManager,
    cores: &[CoreId],
    progress: &mut dyn FnMut(emu_assets::http::Progress),
    cancel: &emu_assets::http::CancelToken,
) -> InstallResult {
    let failed = |e: &CoreError| {
        let why = cores_ui::text::error(e);
        Some(Message::new(|l| {
            transfer_text::install_failed(l, why.shown(l))
        }))
    };
    let first = || {
        let known = manager.catalog()?.cores;
        cores.iter().find(|c| known.contains_key(*c)).cloned()
    };
    let core = match first() {
        Some(core) => core,
        // Unknown list, or older than the core.
        None => {
            manager.refresh(progress, cancel).map_err(|e| failed(&e))?;
            first().ok_or(None)?
        }
    };
    manager
        .install(&core, progress, cancel)
        .map_err(|e| failed(&e))?;
    Ok(core)
}

/// The result of a job that has ended.
fn job_result<T: Send + 'static>(job: &mut Job<Result<T, Message>>) -> Option<Result<T, Message>> {
    let done = job.poll().into_iter().find_map(|e| match e {
        JobEvent::Done(result) => Some(result),
        JobEvent::Progress(_) => None,
    });
    done.or_else(|| {
        job.is_finished()
            .then(|| Err(transfer_text::INTERRUPTED.into()))
    })
}

impl LibraryUi {
    pub(super) fn install_ending(&self) -> bool {
        !self.custom_systems.ending_installs.is_empty()
    }

    /// The user may have given up just after the last check of the installation: the list of cores is read again.
    fn poll_ending_installs(&mut self) {
        let installs = &mut self.custom_systems.ending_installs;
        let before = installs.len();
        installs.retain_mut(|job| {
            job.poll();
            !job.is_finished()
        });
        if installs.len() < before {
            self.cores.mark_dirty();
        }
    }

    fn open_transfer(&mut self, step: Transfer) {
        let step = match step {
            Transfer::Failed(title, why) => {
                let why = self.for_user(&why);
                tracing::warn!("{}: {}", Message::from(title).log(), why.log());
                Transfer::Failed(title, why)
            }
            step => step,
        };
        self.open_dialog(Dialog::Transfer(Box::new(step)));
    }

    /// « Exporter… » of a machine: what the file will hold, then the folder.
    fn start_export(&mut self, id: &str) {
        if self.capture {
            return;
        }
        let machine = if self.config.is_locked() {
            Err(transfer_text::CONFIG_LOCKED.into())
        } else {
            self.read_unread_config().and_then(|()| {
                let catalog = Catalog::load(&self.dirs.custom_systems).catalog;
                transfer::export(&catalog, &self.config, id)
                    .map_err(|e| Message::new(|l| transfer_text::cannot_export(l, &e)))
            })
        };
        match machine {
            Ok(machine) => {
                let id = id.to_owned();
                self.choose_place(Purpose::Export { id, machine });
            }
            Err(why) => self.open_transfer(Transfer::Failed(transfer_text::EXPORT_FAILED, why)),
        }
    }

    /// The window of the system, or the built-in browser where there is none.
    fn choose_place(&mut self, purpose: Purpose) {
        let l = self.config.language();
        let (title, extensions) = match purpose {
            Purpose::Export { .. } => (transfer_text::EXPORT_TITLE, Vec::new()),
            Purpose::Import => (transfer_text::IMPORT_TITLE, vec!["toml".to_owned()]),
        };
        let native = self.custom_systems.browse_from.is_none()
            && file_picker::picker_backend() == PickerBackend::Native;
        let picker = if native {
            Picker::Native(match purpose {
                Purpose::Export { .. } => file_picker::pick_folder_in_background(title.get(l)),
                Purpose::Import => file_picker::pick_file_in_background(
                    title.get(l),
                    &[("emu-rust (.toml)", &["toml"])],
                ),
            })
        } else {
            let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
            let start = self
                .custom_systems
                .browse_from
                .clone()
                .or(home.map(PathBuf::from))
                .unwrap_or_else(|| self.dirs.root.clone());
            Picker::Browser(FileBrowser::new(start, extensions))
        };
        self.open_transfer(Transfer::Choosing(picker, purpose));
    }

    /// « Importer… »: nothing is written before the last answer.
    fn start_import(&mut self) {
        if self.capture {
            return;
        }
        match self.import_allowed() {
            Ok(()) => self.choose_place(Purpose::Import),
            Err(why) => self.import_failed(why),
        }
    }

    fn import_failed(&mut self, why: Message) {
        self.open_transfer(Transfer::Failed(transfer_text::IMPORT_FAILED, why));
    }

    /// Refusals that do not depend on the file.
    fn import_allowed(&mut self) -> Result<(), Message> {
        if self.config.is_locked() {
            return Err(transfer_text::CONFIG_LOCKED.into());
        }
        if self.tidy.busy() || self.publication_waits() || !self.custom_systems.searches.is_empty()
        {
            return Err(transfer_text::IMPORT_BUSY.into());
        }
        self.read_unread_config()
    }

    /// The machines as they are now, and the definition to write among them: the one of the file, with what
    /// the machine it replaces has more: extensions (the scan would remove the games of one that goes away), cores,
    /// databases, and what the file does not say.
    fn import_catalog(
        &mut self,
        draft: &CustomSystemDraft,
    ) -> Result<(Catalog, CustomSystemDraft), Message> {
        self.import_allowed()?;
        let database = draft.database.as_deref();
        let official = Catalog::official();
        if let Some(system) = official
            .systems()
            .iter()
            .find(|s| s.id == draft.id || (database.is_some() && s.libretro_name() == database))
        {
            return Err(Message::new(|l| transfer_text::official(l, &system.name)));
        }
        let CatalogLoad {
            catalog, problems, ..
        } = Catalog::load(&self.dirs.custom_systems);
        if let Some(problem) = problems.iter().find(|p| p.id == draft.id) {
            let file = file_name(&problem.file);
            return Err(Message::new(|l| {
                transfer_text::broken_definition(
                    l,
                    &file,
                    &text::definition_error(l, &problem.error),
                )
            }));
        }
        if let Some(other) = catalog
            .systems()
            .iter()
            .find(|s| s.id != draft.id && database.is_some() && s.libretro_name() == database)
        {
            return Err(Message::new(|l| {
                transfer_text::same_database(l, &other.name)
            }));
        }
        let open = TidyOptions::new(&self.dirs.root, &self.dirs.tidy_journals)
            .and_then(|options| open_switch(&options));
        if let Some(why) = switch_refusal(open, &draft.id) {
            return Err(why);
        }
        let mut draft = draft.clone();
        let computer = draft.computer;
        let refused = |e: DefinitionError| {
            Message::new(|l| transfer_text::definition_refused(l, &text::definition_error(l, &e)))
        };
        let Some(mine) = CustomSystemDraft::from_custom(&catalog, &draft.id) else {
            validate_custom(&draft, &catalog, true).map_err(refused)?;
            return Ok((catalog, draft));
        };
        validate_custom(&draft, &catalog, false).map_err(refused)?;
        if mine.is_disc() != draft.is_disc() {
            return Err(transfer_text::OTHER_KIND.into());
        }
        for extension in mine.extensions {
            // The images of hard disks are a computer's only.
            if mine.computer && !computer && extension == "img" {
                continue;
            }
            if !draft.extensions.contains(&extension) {
                draft.extensions.push(extension);
            }
        }
        draft.database = draft.database.or(mine.database);
        draft.screenscraper = draft.screenscraper.or(mine.screenscraper);
        draft.igdb = draft.igdb.or(mine.igdb);
        draft.ignored_firmware = mine.ignored_firmware;
        // First and in their order: the saves are in the folder of the core, the titles come from the first database.
        let theirs = std::mem::take(&mut draft.cores);
        draft.cores = transfer::united_cores(draft.is_arcade(), mine.cores, theirs);
        let theirs = std::mem::replace(&mut draft.dats, mine.dats);
        draft.dats.extend(theirs);
        let mut seen = Vec::new();
        draft.dats.retain(|dat| {
            let new = !seen.contains(dat);
            seen.push(*dat);
            new
        });
        if let Err(e) = validate_custom(&draft, &catalog, false) {
            return Err(Message::new(|l| {
                transfer_text::not_all_kept(l, &text::definition_error(l, &e))
            }));
        }
        Ok((catalog, draft))
    }

    /// The file was read: the questions, then the writing.
    fn import_read(&mut self, mut file: MachineFile) {
        let catalog = match self.import_catalog(&file.draft) {
            Ok((catalog, draft)) => {
                // The questions are about the machine as it will be.
                file.draft = draft;
                catalog
            }
            Err(why) => return self.import_failed(why),
        };
        let there = catalog.custom(&file.draft.id).is_some();
        let name = catalog.system(&file.draft.id).map(|s| s.name.clone());
        let builtin = emu_assets::cores::CorePreferences::builtin();
        let examined = |core: &str| CoreId::new(core).is_some_and(|c| builtin.is_examined(&c));
        let cores = catalog
            .custom(&file.draft.id)
            .map_or_else(|| file.draft.cores.clone(), |mine| mine.cores.clone());
        let nature_change = replaced_nature(&catalog, &file.draft);
        let import = Import {
            nature_change,
            unverified: cores.iter().filter(|c| !examined(c)).cloned().collect(),
            cores,
            replace: there,
            file,
            keep: Keep::Mine,
            accepted: None,
        };
        match name.filter(|_| there) {
            Some(name) => self.open_transfer(Transfer::AskReplace(import, name)),
            None => self.ask_settings(import),
        }
    }

    /// The machines that use a core, by core: the official ones and the added ones, without the machine `id`. Those the
    /// user deleted and may restore count, and those with an error as long as their cores can be read.
    fn core_users(&self, id: &str) -> BTreeMap<String, BTreeSet<String>> {
        let mut users: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut uses = |core: &str, name: &str| {
            users
                .entry(core.trim().to_owned())
                .or_default()
                .insert(name.to_owned());
        };
        let builtin = emu_assets::cores::CorePreferences::builtin();
        let official = Catalog::official();
        for system in official.systems() {
            for core in builtin.for_system(system.core_key()) {
                uses(core.as_str(), &system.name);
            }
        }
        let CatalogLoad {
            catalog, problems, ..
        } = Catalog::load(&self.dirs.custom_systems);
        let retired = retired_customs(&self.dirs.custom_systems)
            .into_iter()
            .filter(|r| r.why == Retirement::Removed && catalog.custom(&r.id).is_none())
            .map(|r| (r.id, r.file));
        for (other, file) in problems.into_iter().map(|p| (p.id, p.file)).chain(retired) {
            if other != id {
                let (name, cores) = name_and_cores(&file).unwrap_or_default();
                let name = name.unwrap_or(other);
                cores.iter().for_each(|core| uses(core, &name));
            }
        }
        for custom in catalog.customs().filter(|c| c.id != id) {
            let name = catalog.system(&custom.id).map_or(&custom.id, |s| &s.name);
            for core in &custom.cores {
                uses(core, name);
            }
        }
        for (system, core) in self.config.cores.preferred.iter().filter(|(s, _)| *s != id) {
            let known = catalog.system(system).or_else(|| official.system(system));
            uses(core, known.map_or(system, |s| &s.name));
        }
        users
    }

    /// The settings to save for one answer.
    fn merged_settings(&self, file: &MachineFile, keep: Keep) -> crate::config::Config {
        let shared = self.core_users(&file.draft.id).into_keys().collect();
        transfer::merged(&self.config, file, &shared, keep)
    }

    fn ask_settings(&mut self, import: Import) {
        if let Err(why) = self.import_catalog(&import.file.draft) {
            return self.import_failed(why);
        }
        let mine = self.merged_settings(&import.file, Keep::Mine);
        let theirs = self.merged_settings(&import.file, Keep::File);
        if mine == theirs {
            return self.ask_core(import);
        }
        let changed = |core: &String| mine.core_options.get(core) != theirs.core_options.get(core);
        let shared = self
            .core_users(&import.file.draft.id)
            .into_iter()
            .filter(|(core, _)| changed(core))
            .map(|(core, names)| (core, names.into_iter().collect::<Vec<_>>().join(", ")))
            .collect();
        self.open_transfer(Transfer::AskSettings(import, shared));
    }

    fn ask_core(&mut self, import: Import) {
        let installed = self.installed_cores();
        if import.cores.iter().any(|c| installed.contains(c)) {
            return self.finish_import(import);
        }
        // An unknown list is read by the installation.
        let known = self.cores.manager().map(|m| m.catalog());
        let can_install = known.is_some_and(|catalog| {
            catalog.is_none_or(|known| {
                !import.replace
                    || import
                        .cores
                        .iter()
                        .filter_map(|c| CoreId::new(c))
                        .any(|c| known.cores.contains_key(&c))
            })
        });
        self.open_core_question(import, can_install, None);
    }

    fn installed_cores(&self) -> BTreeSet<String> {
        let installed = self.cores.manager().map(|m| m.installed());
        let installed = installed.unwrap_or_default().into_iter();
        installed.map(|core| core.id.to_string()).collect()
    }

    fn open_core_question(&mut self, import: Import, can_install: bool, why: Option<Message>) {
        let installed = self.installed_cores();
        let mut others = import.file.draft.cores.clone();
        others.retain(|core| !import.cores.contains(core));
        let others_installed = others.iter().any(|core| installed.contains(core));
        if others_installed {
            others.retain(|core| installed.contains(core));
        }
        let question = CoreQuestion {
            can_install,
            others,
            others_installed,
            why,
        };
        self.open_transfer(Transfer::AskCore(import, question));
    }

    /// Installs the first core of the list that exists for this system; the machine is written after it.
    fn install_then_import(&mut self, import: Import, ctx: &egui::Context) {
        let Some(manager) = self.cores.manager().cloned() else {
            return self.open_core_question(import, false, None);
        };
        let cores: Vec<CoreId> = import.cores.iter().filter_map(|c| CoreId::new(c)).collect();
        let job = Job::spawn(
            "machine-core-install",
            notify(ctx),
            move |progress, cancel| install_first(&manager, &cores, progress, cancel),
        );
        self.open_transfer(Transfer::Installing(import, job, None));
    }

    fn core_installed(&mut self, mut import: Import, result: InstallResult) {
        self.cores.mark_dirty();
        match result {
            Ok(core) => {
                let unverified = import.unverified.iter().any(|c| c == core.as_str());
                import.accepted = unverified.then_some(core);
                self.finish_import(import);
            }
            Err(None) => self.open_core_question(import, false, None),
            Err(Some(why)) => {
                let why = self.for_user(&why);
                tracing::warn!("import: {}", why.log());
                self.open_core_question(import, true, Some(why));
            }
        }
    }

    /// An answer to a question of the import.
    fn import_answered(&mut self, step: Transfer, answer: &TransferPick, ctx: &egui::Context) {
        match step {
            Transfer::AskReplace(import, _) => self.ask_settings(import),
            Transfer::AskSettings(mut import, _) => {
                if matches!(answer, TransferPick::TakeFile) {
                    import.keep = Keep::File;
                }
                self.ask_core(import);
            }
            Transfer::AskCore(import, _) if matches!(answer, TransferPick::WithoutCore) => {
                self.finish_import(import);
            }
            Transfer::AskCore(import, _) => self.install_then_import(import, ctx),
            step => self.open_transfer(step),
        }
    }

    /// Every answer is there: the definition, then the settings.
    fn finish_import(&mut self, import: Import) {
        match self.write_import(&import) {
            Ok(()) => {
                let draft = import.file.draft;
                let there = self.dirs.root.join("roms").join(&draft.id).exists();
                self.focus = Some(super::Focus::Grid);
                self.request_catalog_publication(Some(AfterPublish::Added {
                    names: vec![draft.name],
                    existing: there.then(|| draft.id.clone()).into_iter().collect(),
                    ids: vec![draft.id],
                    joined: None,
                }));
            }
            Err(why) => self.import_failed(why),
        }
    }

    fn write_import(&mut self, import: &Import) -> Result<(), Message> {
        let (catalog, draft) = self.import_catalog(&import.file.draft)?;
        // The warning of a change of nature must have been shown for what is written.
        if catalog.custom(&draft.id).is_some() != import.replace
            || replaced_nature(&catalog, &draft) != import.nature_change
        {
            return Err(transfer_text::MACHINE_CHANGED.into());
        }
        let mut config = self.merged_settings(&import.file, import.keep);
        if let Some(core) = &import.accepted {
            config
                .custom_systems
                .content_accepted
                .insert(core.to_string());
        }
        let dir = self.dirs.custom_systems.clone();
        let refused = |e: String| Message::new(|l| text::custom_write_failed(l, &e));
        let old = match catalog.custom(&draft.id) {
            Some(custom) => Some(std::fs::read(&custom.file).map_err(|e| refused(e.to_string()))?),
            None => None,
        };
        let had_dir = dir.exists();
        let remove_new_dir = || {
            if !had_dir {
                // Only if empty.
                let _ = std::fs::remove_dir(&dir);
            }
        };
        let path = write_custom(&dir, &draft, &catalog).map_err(|e| {
            remove_new_dir();
            refused(e.to_string())
        })?;
        let Err(cause) = config.save(&self.dirs.config_file) else {
            self.config = config;
            let accepted = self.config.custom_systems.content_accepted.clone();
            self.cores.set_content_accepted(accepted);
            return Ok(());
        };
        let cause = cause.to_string();
        // Both or nothing: the definition as it was.
        let undone = match &old {
            Some(bytes) => write_atomic(&path, bytes, FileMode::Default),
            None => std::fs::remove_file(&path),
        };
        match undone {
            Ok(()) => {
                remove_new_dir();
                Err(Message::new(|l| transfer_text::not_imported(l, &cause)))
            }
            Err(undo) => {
                let undo = undo.to_string();
                self.request_catalog_publication(None);
                Err(Message::new(|l| {
                    transfer_text::half_imported(l, &cause, &undo)
                }))
            }
        }
    }

    /// Dialog of an export or an import. The safe choice has the focus.
    pub(super) fn transfer_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::Transfer(step)) = self.dialog.take() else {
            return;
        };
        let Some(mut step) = self.poll_transfer(*step, ctx) else {
            return;
        };
        let focus = std::mem::take(&mut self.focus_dialog);
        match draw_transfer(ctx, &mut step, focus) {
            None => self.dialog = Some(Dialog::Transfer(Box::new(step))),
            Some(TransferPick::Close) => {
                if let Transfer::Installing(_, job, _) = step {
                    job.cancel();
                    self.custom_systems.ending_installs.push(job);
                }
                self.focus = Some(super::Focus::Grid);
            }
            Some(
                answer @ (TransferPick::Yes | TransferPick::TakeFile | TransferPick::WithoutCore),
            ) => self.import_answered(step, &answer, ctx),
            Some(TransferPick::Place(path)) => {
                if let Transfer::Choosing(_, purpose) = step {
                    self.place_chosen(purpose, path, ctx);
                }
            }
        }
    }

    /// The step to draw, once what ran in the background is over; `None`: another one was opened, or none is left.
    fn poll_transfer(&mut self, mut step: Transfer, ctx: &egui::Context) -> Option<Transfer> {
        match &mut step {
            Transfer::Choosing(Picker::Native(rx), _) => match rx.try_recv() {
                Err(TryRecvError::Empty) => Some(step),
                Ok(Some(path)) => {
                    if let Transfer::Choosing(_, purpose) = step {
                        self.place_chosen(purpose, path, ctx);
                    }
                    None
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.focus = Some(super::Focus::Grid);
                    None
                }
            },
            Transfer::Writing(job, left_out) => {
                let Some(result) = job_result(job) else {
                    return Some(step);
                };
                let left_out = std::mem::take(left_out);
                self.open_transfer(match result {
                    Ok(file) => Transfer::Exported { file, left_out },
                    Err(why) => Transfer::Failed(transfer_text::EXPORT_FAILED, why),
                });
                None
            }
            Transfer::Installing(_, job, progress) => {
                let mut result = None;
                for event in job.poll() {
                    match event {
                        JobEvent::Progress(p) => *progress = Some(p),
                        JobEvent::Done(done) => result = Some(done),
                    }
                }
                if result.is_none() && job.is_finished() {
                    result = Some(Err(Some(transfer_text::INTERRUPTED.into())));
                }
                let Some(result) = result else {
                    return Some(step);
                };
                if let Transfer::Installing(import, ..) = step {
                    self.core_installed(import, result);
                }
                None
            }
            Transfer::Reading(job) => {
                match job_result(job) {
                    None => return Some(step),
                    Some(Ok(file)) => self.import_read(file),
                    Some(Err(why)) => self.import_failed(why),
                }
                None
            }
            _ => Some(step),
        }
    }

    fn place_chosen(&mut self, purpose: Purpose, path: PathBuf, ctx: &egui::Context) {
        let step = match purpose {
            Purpose::Export { id, machine } => {
                let Exported { text, left_out } = machine;
                let job = Job::spawn("machine-export", notify(ctx), move |_, _| {
                    write_export(&path, &id, &text).map_err(|e| {
                        let e = e.to_string();
                        Message::new(|l| transfer_text::folder_refused(l, &e))
                    })
                });
                Transfer::Writing(job, left_out)
            }
            Purpose::Import => {
                Transfer::Reading(Job::spawn("machine-import", notify(ctx), move |_, _| {
                    read_machine(&path)
                }))
            }
        };
        self.open_transfer(step);
    }
}

fn draw_transfer(ctx: &egui::Context, step: &mut Transfer, focus: bool) -> Option<TransferPick> {
    let l = lang::of(ctx);
    let escape = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut pick = None;
    egui::Modal::new(egui::Id::unique("library-transfer")).show(ctx, |ui| {
        ui.set_max_width(620.0);
        let title = match step {
            Transfer::Choosing(_, Purpose::Export { .. }) | Transfer::Writing(..) => {
                transfer_text::EXPORT_TITLE
            }
            Transfer::Exported { .. } => transfer_text::EXPORT_DONE,
            Transfer::Choosing(_, Purpose::Import) | Transfer::Reading(_) => {
                transfer_text::IMPORT_TITLE
            }
            Transfer::AskReplace(..) => transfer_text::REPLACE_TITLE,
            Transfer::AskSettings(..) => transfer_text::SETTINGS_TITLE,
            Transfer::AskCore(..) | Transfer::Installing(..) => transfer_text::CORE_TITLE,
            Transfer::Failed(title, _) => *title,
        };
        ui.heading(title.get(l));
        let mut closing = transfer_text::CANCEL;
        let mut safe = None;
        let mut answers: Vec<(Tr, TransferPick)> = Vec::new();
        match step {
            Transfer::Choosing(Picker::Browser(browser), purpose) => {
                let outcome = browser.show(ui);
                let folder = matches!(purpose, Purpose::Export { .. });
                let here = folder && ui.button(transfer_text::EXPORT_HERE.get(l)).clicked();
                pick = match outcome {
                    // A file: its folder is meant.
                    Some(BrowserOutcome::Picked(file)) if folder => {
                        let dir = file.parent().map(Path::to_owned);
                        Some(TransferPick::Place(dir.unwrap_or(file)))
                    }
                    Some(BrowserOutcome::Picked(file)) => Some(TransferPick::Place(file)),
                    Some(BrowserOutcome::Cancelled) => Some(TransferPick::Close),
                    None => here.then(|| TransferPick::Place(browser.dir().to_owned())),
                };
                // It has its own « Annuler ».
                return;
            }
            Transfer::Choosing(Picker::Native(_), _) => {
                waiting(ui, transfer_text::CHOOSING.get(l));
                return;
            }
            Transfer::Writing(..) | Transfer::Reading(_) => {
                waiting(ui, transfer_text::WORKING.get(l));
            }
            Transfer::Exported { file, left_out } => {
                closing = text::OK;
                ui.add(egui::Label::new(transfer_text::exported(l, file)).selectable(true));
                if !left_out.is_empty() {
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .show(ui, |ui| ui.label(transfer_text::left_out(l, left_out)));
                }
            }
            Transfer::AskReplace(import, name) => {
                ui.label(transfer_text::replace_body(l, name));
                if let Some(change) = import.nature_change {
                    draw_nature_warning(ui, l, change);
                }
                answers.push((transfer_text::REPLACE, TransferPick::Yes));
            }
            Transfer::AskSettings(_, shared) => {
                ui.label(transfer_text::SETTINGS_BODY.get(l));
                for (core, machines) in shared {
                    ui.label(transfer_text::shared_core(l, core, machines));
                }
                safe = Some((transfer_text::KEEP_MINE, TransferPick::Yes));
                answers.push((transfer_text::USE_FILE, TransferPick::TakeFile));
            }
            Transfer::AskCore(import, question) => {
                let can_install = question.can_install;
                ui.label(if import.replace {
                    transfer_text::core_in_place(l, &import.cores)
                } else {
                    transfer_text::core_missing(l, &import.cores)
                });
                ui.label(match (can_install, import.replace) {
                    (true, _) => transfer_text::CORE_DOWNLOAD.get(l),
                    (false, true) => transfer_text::NO_CORE_IN_PLACE.get(l),
                    (false, false) => transfer_text::NO_CORE_HERE.get(l),
                });
                if can_install && !import.unverified.is_empty() {
                    ui.label(transfer_text::unverified(l, &import.unverified));
                }
                if question.others.is_empty() {
                    ui.label(transfer_text::WITHOUT_ANY_CORE.get(l));
                } else {
                    let line = transfer_text::other_core(
                        l,
                        can_install,
                        &question.others,
                        question.others_installed,
                        &import.cores,
                    );
                    ui.colored_label(super::WARNING, line);
                }
                if let Some(why) = &question.why {
                    crate::copyable::message(ui, super::ERROR, why.shown(l));
                }
                if can_install {
                    answers.push((transfer_text::INSTALL, TransferPick::Yes));
                }
                answers.push((transfer_text::WITHOUT_CORE, TransferPick::WithoutCore));
            }
            Transfer::Installing(_, _, progress) => {
                waiting(ui, cores_ui::text::ADD_INSTALLING.get(l));
                if let Some(p) = progress {
                    ui.label(cores_ui::text::progress(l, p.done, p.total));
                }
            }
            Transfer::Failed(_, why) => {
                closing = text::OK;
                crate::copyable::message(ui, super::ERROR, why.shown(l));
            }
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            // The safe choice first: it holds the focus. « Annuler » is always there, last when it is not the safe one.
            match safe {
                Some(safe) => {
                    answers.insert(0, safe);
                    answers.push((closing, TransferPick::Close));
                }
                None => answers.insert(0, (closing, TransferPick::Close)),
            }
            for (i, (label, answer)) in answers.into_iter().enumerate() {
                let button = ui.button(label.get(l));
                if focus && i == 0 {
                    button.request_focus();
                }
                if button.clicked() {
                    pick = Some(answer);
                }
            }
            if escape {
                pick = Some(TransferPick::Close);
            }
        });
    });
    pick
}

fn waiting(ui: &mut Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(label);
    });
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::lang::Lang;

    fn problem(file: &str, error: DefinitionError) -> DefinitionProblem {
        DefinitionProblem {
            file: PathBuf::from("systems").join(file),
            id: file.trim_end_matches(".toml").to_owned(),
            error,
        }
    }

    fn retired(id: &str, why: Retirement) -> RetiredSystem {
        RetiredSystem {
            id: id.to_owned(),
            file: PathBuf::from(".retired").join(format!("{id}-1.toml")),
            why,
            retired_unix: 1,
        }
    }

    #[test]
    fn the_definitions_beyond_the_bound_are_one_group_and_the_others_keep_their_line() {
        let mut problems = vec![problem("broken.toml", DefinitionError::NoCore)];
        for i in 0..44 {
            problems.push(problem(
                &format!("late{i:02}.toml"),
                DefinitionError::TooManyDefinitions,
            ));
        }
        let summary = summarize_problems(&problems);
        assert_eq!(summary.lines.len(), 1);
        assert!(summary.lines[0].log().starts_with("broken.toml: "));
        assert_eq!(summary.too_many.len(), 44);
        assert_eq!(summary.too_many[0], "late00.toml");
        assert_eq!(
            text::too_many_definitions(Lang::Fr, summary.too_many.len(), 256),
            "44 définitions ignorées au-delà de 256"
        );
        assert_eq!(
            text::too_many_definitions(Lang::Fr, 1, 256),
            "1 définition ignorée au-delà de 256"
        );
    }

    #[test]
    fn a_replaced_definition_says_which_system_replaced_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mysnes-1.replaced.toml");
        let database = "Nintendo - Super Nintendo Entertainment System";
        std::fs::write(
            &file,
            format!("format = 1\n[system]\nid = \"mysnes\"\ndatabase = \"{database}\"\n"),
        )
        .unwrap();
        let replaced = RetiredSystem {
            file,
            ..retired("mysnes", Retirement::Replaced)
        };
        let rows = retired_rows(vec![replaced], &Catalog::official());
        assert_eq!(rows[0].replaced_by.as_deref(), Some("Super Nintendo"));
    }

    /// About 12 KiB of tables inside tables, more than the stack of a thread can take.
    fn deep_definition() -> (tempfile::TempDir, std::path::PathBuf) {
        let key = vec!["a"; 79].join(".");
        let deep = format!(
            "{key} = {}1{}",
            format!("{{ {key} = ").repeat(78),
            " }".repeat(78)
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("deep.toml");
        std::fs::write(&file, deep).unwrap();
        (dir, file)
    }

    fn on_a_small_stack<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
        let thread = std::thread::Builder::new().stack_size(1 << 20);
        thread.spawn(run).unwrap().join().unwrap()
    }

    #[test]
    fn a_deep_retired_definition_cannot_overflow_the_stack() {
        let (_dir, file) = deep_definition();
        let name = on_a_small_stack(move || replaced_by_name(&file, &Catalog::official()));
        assert_eq!(name, None);
    }

    #[test]
    fn the_cores_of_a_deep_definition_cannot_overflow_the_stack() {
        let (dir, _file) = deep_definition();
        let systems = dir.path().to_owned();
        let cores = on_a_small_stack(move || {
            crate::library::tidy::switch::definition_cores(&systems, "deep", None)
        });
        assert!(cores.is_empty(), "{cores:?}");
    }

    #[test]
    fn restore_is_offered_for_a_removed_definition_only() {
        let catalog = Catalog::official();
        let rows = retired_rows(
            vec![
                retired("gone", Retirement::Removed),
                retired("swapped", Retirement::Replaced),
            ],
            &catalog,
        );
        assert!(rows[0].can_restore, "a removed definition comes back");
        assert!(!rows[1].can_restore, "a replaced one is never offered");
    }

    #[test]
    fn forgetting_the_games_of_an_active_id_only_forgets_the_frozen_ones() {
        // `snes` is an official id: a retired definition of that id shares the official's rows.
        let official = Catalog::official();
        let rows = retired_rows(
            vec![
                retired("snes", Retirement::Removed),
                retired("gone", Retirement::Removed),
                retired("swapped", Retirement::Replaced),
            ],
            &official,
        );
        assert!(rows.iter().all(|r| r.can_forget), "offered for each one");
        assert!(matches!(
            forget_plan(&official, "snes"),
            (ForgetDats::Keep, ForgetScope::Frozen(_))
        ));
        assert!(matches!(
            forget_plan(&official, "gone"),
            (ForgetDats::Remove, ForgetScope::All)
        ));
    }

    fn proposal(id: &str, kind: SwitchKind) -> SwitchProposal {
        let official = Catalog::official().system("snes").unwrap().clone();
        SwitchProposal {
            custom_id: id.to_owned(),
            official,
            kind,
        }
    }

    #[test]
    fn only_an_uncertain_conflict_asks_to_forget_the_games() {
        let switches = [
            proposal("snes", SwitchKind::Uncertain),
            proposal("megadrive", SwitchKind::InPlace),
        ];
        assert_eq!(
            delete_kind(&switches, "snes"),
            DeleteKind::Uncertain {
                official: Catalog::official().system("snes").unwrap().name.clone()
            }
        );
        assert_eq!(delete_kind(&switches, "megadrive"), DeleteKind::Plain);
        assert_eq!(delete_kind(&switches, "other"), DeleteKind::Plain);
    }

    #[test]
    fn the_notice_of_an_addition_names_the_folder_and_says_when_it_was_already_there() {
        let names = ["Acme".to_owned()];
        let ids = ["acme".to_owned()];
        let fresh = text::added_body(Lang::Fr, &names, &ids, &[]);
        assert!(
            fresh.contains("roms/acme/") && !fresh.contains("existait"),
            "{fresh}"
        );
        let known = text::added_body(Lang::Fr, &names, &ids, &ids);
        assert!(known.contains("existait déjà"), "{known}");
    }

    fn draft_of(extensions: &[&str]) -> CustomSystemDraft {
        CustomSystemDraft {
            id: "fic".into(),
            name: "Fic".into(),
            database: None,
            extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
            dats: Vec::new(),
            screenscraper: None,
            igdb: None,
            cores: vec!["fic_core".into()],
            ignored_firmware: Vec::new(),
            computer: false,
            origin: emu_library::DefinitionOrigin {
                core: "fic_core".into(),
                info_name: None,
                created_by: "t".into(),
                created_unix: 1,
            },
        }
    }

    #[test]
    fn recalculating_keeps_the_extensions_of_the_kind_of_the_machine() {
        let reported: Vec<String> = ["pce", "cue", "CHD", "m3u"].map(str::to_owned).into();
        assert_eq!(recalculated(true, false, &reported), ["cue", "chd"]);
        assert_eq!(recalculated(false, false, &reported), ["pce"]);
        // A computer keeps the images of hard disks.
        let disks = ["dsk".to_owned(), "img".to_owned()];
        assert_eq!(recalculated(false, true, &disks), ["dsk", "img"]);
        assert_eq!(recalculated(false, false, &disks), ["dsk"]);
    }

    /// The extensions typed by hand never turn a machine of cartridges into one of CDs, nor the reverse.
    #[test]
    fn the_extensions_field_keeps_the_kind_of_the_machine() {
        let typed = |from: &[&str], text: &str| {
            apply_edit(draft_of(from), "Fic", text, "", "")
                .map(|d| d.extensions)
                .map_err(|e| e.get(Lang::En).to_owned())
        };
        assert_eq!(
            typed(&["cue"], "iso, chd"),
            Ok(vec!["iso".to_owned(), "chd".to_owned()])
        );
        assert_eq!(
            typed(&["cue"], "cue, bin"),
            Err("This machine reads CDs: only cue, chd and iso.".to_owned())
        );
        assert_eq!(
            typed(&["pce"], "cue"),
            Err("This machine reads cartridges: cue, chd and iso are for CD machines.".to_owned())
        );
        assert_eq!(typed(&["pce"], "sgx"), Ok(vec!["sgx".to_owned()]));
    }
}
