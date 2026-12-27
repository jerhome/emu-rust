//! « Infos » window of the selected game (8.3). The facts are read once, when it opens; the texts are made when they
//! are shown, so they follow the language. No full path, on screen or copied: only the button of the folder knows it.

use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, SystemTime};

use egui::{Key, Label, Response, ScrollArea, Ui, vec2};
use emu_assets::cores::CoreId;
use emu_assets::jobs::{Job, JobEvent};
use emu_library::{ArcadeStatus, DiscRegion, Game, GameId, Identification, SystemInfo, SystemKind};
use emu_runtime::{
    ContentSpec, MediaSet, RuntimeError, SaveNamePreview, identity_request_for, preview_save_name,
};

use super::arcade_samples::{SamplesError, add_samples, samples_path};
use super::arcade_ui::ArcadeReport;
use super::cd32x::{Cd32xMark, cd32x_mark};
use super::custom_systems::Picker;
use super::home::take_arrow;
use super::{Dialog, Focus, LibraryUi, arcade_text, home_text, notify, text, transfer_text};
use crate::app::originals_there;
use crate::content::is_m3u;
use crate::file_picker::{self, BrowserOutcome, FileBrowser, PickerBackend};
use crate::lang::{self, Lang, Message, Tr, tr};
use crate::launch_prepare::naming_spec;
use crate::ui::CopyKind;
use crate::ui::text::{
    ORIGINAL_MISSING, format_size, format_time, preparation_error, reset_confirm,
    sanitize_core_line,
};
use crate::{GameContent, cores_ui};

/// Taller, the list scrolls.
const LIST_H: f32 = 360.0;
/// One press of Up or Down in the list.
const SCROLL_STEP: f32 = 40.0;

const DELETE_COPY_YES: Tr = Tr::new("Supprimer", "Delete");
const DELETING_COPY: Tr = Tr::new("Suppression…", "Deleting…");
const COPY_DELETED: Tr = Tr::new("Copie de travail supprimée.", "Working copy deleted.");

/// Regions named in the titles of the DATs.
const REGIONS: [&str; 38] = [
    "world",
    "europe",
    "usa",
    "japan",
    "asia",
    "argentina",
    "australia",
    "austria",
    "belgium",
    "brazil",
    "canada",
    "china",
    "croatia",
    "denmark",
    "finland",
    "france",
    "germany",
    "greece",
    "hong kong",
    "india",
    "ireland",
    "israel",
    "italy",
    "korea",
    "latin america",
    "mexico",
    "netherlands",
    "new zealand",
    "norway",
    "poland",
    "portugal",
    "russia",
    "scandinavia",
    "spain",
    "sweden",
    "taiwan",
    "uk",
    "united kingdom",
];

pub(super) struct Infos {
    /// The game of the window.
    game: GameId,
    title: String,
    system: String,
    core: Option<InfosCore>,
    identification: Identification,
    region: Option<InfosRegion>,
    mark: Cd32xMark,
    files: Vec<InfosFile>,
    /// To open; never drawn nor copied.
    folder: Option<PathBuf>,
    arcade: Option<InfosArcade>,
    /// Kept copies of a game of an added machine, one button each.
    copies: Vec<KeptCopy>,
    /// « Ajouter les sons… » or « Supprimer la copie… » under way.
    step: Option<Step>,
    /// How the last one ended.
    note: Option<Message>,
}

struct InfosArcade {
    report: ArcadeReport,
    title: String,
    /// Name of the archive.
    file: String,
    sounds: Option<Sounds>,
}

/// The separate sounds the core of the game reads.
struct Sounds {
    name: String,
    /// Never drawn nor copied.
    dest: PathBuf,
    present: bool,
}

enum Step {
    Choosing(Picker),
    Copying(Job<Result<(), SamplesError>>, PathBuf),
    AskDelete(KeptCopy),
    /// `None`: the original is gone, nothing was deleted.
    Deleting(Job<Option<Result<bool, RuntimeError>>>),
    /// The archive chosen, while the question is asked.
    AskReplace(PathBuf),
}

/// What a button of the steps asks for.
enum Asked {
    Back,
    Choose,
    Copy(PathBuf, bool),
    AskDelete(KeptCopy),
    Delete(KeptCopy),
}

/// A folder of working copies of the game, under one core.
#[derive(Clone)]
struct KeptCopy {
    core: String,
    /// Named only when the core has several: an older one is kept when the file of the game changes.
    folder: Option<String>,
    saves_core_dir: PathBuf,
    /// Never drawn nor copied.
    dir: PathBuf,
    /// Last write, shown when the core has several.
    written: Option<SystemTime>,
    bytes: u64,
    kind: CopyKind,
    /// The files of the game.
    originals: Vec<PathBuf>,
}

impl KeptCopy {
    /// Whether every file the copy was made from is still there. Only its folder knows the disks added in the game;
    /// when it does not tell, the copy may be the last one.
    fn has_originals(&self) -> bool {
        originals_there(&self.originals)
            && emu_runtime::work_folder_sources(&self.dir)
                .is_some_and(|sources| originals_there(&sources))
    }

    fn label(&self, l: Lang) -> String {
        let (core, size) = (&self.core, format_size(l, self.bytes));
        let core = self.folder.as_ref().map_or_else(
            || core.clone(),
            |folder| format!("{core}, {folder}, {}", format_time(l, self.written)),
        );
        tr!(
            l,
            "Supprimer la copie de travail de {core} ({size})…",
            "Delete the {core} working copy ({size})…"
        )
    }
}

/// Newest write among the files of a folder of copies, its manifest left out: a launch rewrites it.
fn last_write(folder: &Path) -> Option<SystemTime> {
    let entries = std::fs::read_dir(folder).ok()?;
    entries
        .flatten()
        .filter(|e| e.file_name() != ".emu-rust-disks")
        .filter_map(|e| {
            if e.file_type().ok()?.is_dir() {
                last_write(&e.path())
            } else {
                e.metadata().ok()?.modified().ok()
            }
        })
        .max()
}

fn not_deleted(error: &RuntimeError) -> Message {
    let why = preparation_error(error);
    Message::new(|l| {
        let why = why.shown(l);
        tr!(
            l,
            "La copie de travail n'a pas été supprimée : {why}",
            "The working copy was not deleted: {why}"
        )
    })
}

impl InfosArcade {
    fn lines(&self, l: Lang) -> Vec<String> {
        let mut lines = vec![arcade_text::FILE_CHECK.get(l).to_owned()];
        lines.extend(self.report.cores.iter().map(|c| {
            let line = arcade_text::core_line(l, &c.name, c.status, c.installed, c.kept);
            format!("- {line}")
        }));
        let name = &self.report.name;
        if let Some(check) = &self.report.check {
            match check.status {
                ArcadeStatus::Complete => {}
                ArcadeStatus::Unchecked => lines.push(arcade_text::not_checked(l, name)),
                ArcadeStatus::Unknown => {
                    lines.push(arcade_text::not_listed(l, &self.file, name));
                }
                _ => lines.push(arcade_text::incomplete(l, &self.title, name, check)),
            }
            if check.poor {
                lines.push(arcade_text::poor(l, name));
            }
        }
        if let Some(sounds) = &self.sounds {
            lines.push(arcade_text::sounds(l, &sounds.name, sounds.present));
        }
        lines
    }
}

struct InfosCore {
    name: String,
    installed: bool,
}

enum InfosRegion {
    Disc(DiscRegion),
    /// The mention of the title, as it is.
    Tag(String),
}

struct InfosFile {
    path: String,
    /// File of the archive noted by the scan.
    entry: Option<String>,
}

impl Infos {
    /// The text of the window, also the one copied.
    pub(super) fn lines(&self, l: Lang) -> Vec<String> {
        let mut lines = vec![
            home_text::field(l, home_text::INFOS_TITLE, &self.title),
            home_text::field(l, home_text::INFOS_SYSTEM, &self.system),
        ];
        let core = match &self.core {
            Some(core) if core.installed => core.name.clone(),
            Some(core) => home_text::core_not_installed(l, &core.name),
            None => home_text::INFOS_NO_CORE.get(l).to_owned(),
        };
        lines.push(home_text::field(l, home_text::INFOS_CORE, &core));
        let how = match self.identification {
            Identification::Sha1 | Identification::Crc32Size => home_text::BY_CONTENT,
            Identification::Serial => home_text::BY_SERIAL,
            Identification::Name => home_text::BY_NAME,
            Identification::Unknown => home_text::NOT_RECOGNIZED,
        };
        lines.push(home_text::field(l, home_text::INFOS_RECOGNIZED, how.get(l)));
        let region = match &self.region {
            Some(InfosRegion::Disc(region)) => text::region_name(l, *region),
            Some(InfosRegion::Tag(tag)) => tag,
            None => home_text::REGION_UNKNOWN.get(l),
        };
        lines.push(home_text::field(l, home_text::INFOS_REGION, region));
        let mark = match self.mark {
            Cd32xMark::No => None,
            Cd32xMark::Detected => Some(home_text::CD32X_DETECTED),
            Cd32xMark::Manual => Some(home_text::CD32X_MARKED),
        };
        if let Some(mark) = mark {
            lines.push(home_text::field(l, home_text::INFOS_CD32X, mark.get(l)));
        }
        let files = self.files.iter().map(|f| match &f.entry {
            Some(entry) => home_text::file_read(l, &f.path, entry),
            None => f.path.clone(),
        });
        let mut files: Vec<String> = files.collect();
        if files.len() == 1 {
            lines.push(home_text::field(
                l,
                home_text::INFOS_FILES,
                &files.remove(0),
            ));
        } else {
            let head = home_text::field(l, home_text::INFOS_FILES, "");
            lines.push(head.trim_end().to_owned());
            lines.extend(files.iter().map(|file| format!("- {file}")));
        }
        if let Some(arcade) = &self.arcade {
            lines.extend(arcade.lines(l));
        }
        lines
    }
}

/// `path` below the deepest folder of ROMs that holds it, compared folder by folder; else its name alone. Links, case
/// and `\\?\` are not resolved: the name alone too.
pub(super) fn shown_path(path: &Path, roots: &[PathBuf]) -> String {
    let normal = |c: Component| matches!(c, Component::Normal(_));
    let below = roots
        .iter()
        // Below a whole disk, the path would be the full one.
        .filter(|root| root.components().any(normal))
        .filter_map(|root| path.strip_prefix(root).ok())
        .filter(|rest| !rest.as_os_str().is_empty() && rest.components().all(normal))
        .min_by_key(|rest| rest.components().count());
    let name = || path.file_name().map(Path::new);
    let shown = below.or_else(name).unwrap_or(Path::new(""));
    sanitize_core_line(&shown.to_string_lossy())
}

/// "USA, Europe" of "Dune (USA, Europe) (Rev 1)": the first mention made of regions only.
pub(super) fn region_tag(title: &str) -> Option<&str> {
    title
        .split('(')
        .skip(1)
        .filter_map(|part| part.split_once(')'))
        .map(|(tag, _)| tag.trim())
        .find(|tag| {
            tag.split(',')
                .all(|r| REGIONS.contains(&r.trim().to_lowercase().as_str()))
        })
}

impl LibraryUi {
    /// Does nothing without a selected game.
    pub(super) fn open_infos(&mut self) {
        let Some(game) = self.selected_game() else {
            return;
        };
        let infos = self.infos_of(game);
        self.open_dialog(Dialog::Infos(Box::new(infos)));
    }

    /// Nothing is opened: neither the archive nor the discs.
    fn infos_of(&self, game: &Game) -> Infos {
        let roots = self.scan_roots();
        let core = self.game_core(game).map(|(id, installed)| {
            let info = self.cores.manager().and_then(|m| m.info(&id));
            let name = info.map_or_else(|| id.to_string(), |i| i.display_name);
            InfosCore {
                name: sanitize_core_line(&name),
                installed,
            }
        });
        // The name of a folder is no mention.
        let tag = if game.is_dir {
            None
        } else {
            region_tag(&game.title)
        };
        let region = match (game.region, tag) {
            (Some(region), _) => Some(InfosRegion::Disc(region)),
            (None, Some(tag)) => Some(InfosRegion::Tag(sanitize_core_line(tag))),
            (None, None) => None,
        };
        let mut paths = vec![&game.path];
        for path in &game.media {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        let files = paths.into_iter().enumerate().map(|(i, path)| InfosFile {
            path: shown_path(path, &roots),
            entry: game
                .entry
                .as_deref()
                .filter(|_| i == 0)
                .map(sanitize_core_line),
        });
        let folder = if game.is_dir {
            Some(game.path.as_path())
        } else {
            game.path.parent().filter(|p| !p.as_os_str().is_empty())
        };
        let system = emu_library::system(&game.system);
        let arcade = self.arcade_report(game.id).map(|report| {
            let samples = report.check.as_ref().and_then(|c| c.samples.as_deref());
            let sounds = samples.and_then(|name| {
                let dest = samples_path(&self.dirs.system, &report.core, name)?;
                Some(Sounds {
                    name: name.to_owned(),
                    present: dest.is_file(),
                    dest,
                })
            });
            let file = game.path.file_name().unwrap_or_default();
            InfosArcade {
                title: sanitize_core_line(&game.title),
                file: sanitize_core_line(&file.to_string_lossy()),
                sounds,
                report,
            }
        });
        Infos {
            game: game.id,
            title: sanitize_core_line(&game.title),
            system: sanitize_core_line(system.map_or(&game.system, |s| &s.name)),
            core,
            identification: game.identification,
            region,
            mark: cd32x_mark(game, &self.config.library.cd32x),
            files: files.collect(),
            folder: folder.filter(|_| !self.container).map(Path::to_owned),
            arcade,
            copies: self.kept_copies(game),
            step: None,
            note: None,
        }
    }

    /// The working copies of a game of an added machine, under every core that has saves. Reads only.
    fn kept_copies(&self, game: &Game) -> Vec<KeptCopy> {
        let Some(system) = emu_library::system(&game.system).filter(|s| s.is_custom()) else {
            return Vec::new();
        };
        let Ok(folders) = std::fs::read_dir(&self.dirs.saves) else {
            return Vec::new();
        };
        let mut cores: Vec<CoreId> = folders
            .flatten()
            .filter(|f| f.path().is_dir())
            .filter_map(|f| CoreId::new(f.file_name().to_str()?))
            .collect();
        cores.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        let kind = if system.kind == SystemKind::Computer {
            CopyKind::Computer
        } else {
            CopyKind::Cartridge
        };
        let mut sources = vec![game.path.clone()];
        sources.extend(game.media.iter().cloned());
        let mut copies = Vec::new();
        for core in cores {
            let saves_core_dir = self.dirs.saves.join(core.as_str());
            let Some(save_name) = self.save_name_under(&core, system, game) else {
                continue;
            };
            let found = emu_runtime::work_folders(&saves_core_dir, &save_name, &sources)
                .unwrap_or_else(|e| {
                    let why = crate::ui::text::runtime_detail(&e);
                    tracing::warn!("working copies of {core} not listed: {why}");
                    Vec::new()
                });
            if found.is_empty() {
                continue;
            }
            let info = self.cores.manager().and_then(|m| m.info(&core));
            let name = info.map_or_else(|| core.to_string(), |i| i.display_name);
            let several = found.len() > 1;
            copies.extend(found.into_iter().map(|folder| {
                let named = folder.dir.file_name().filter(|_| several);
                KeptCopy {
                    core: sanitize_core_line(&name),
                    folder: named.map(|n| sanitize_core_line(&n.to_string_lossy())),
                    saves_core_dir: saves_core_dir.clone(),
                    written: last_write(&folder.dir),
                    dir: folder.dir,
                    bytes: folder.bytes,
                    kind,
                    originals: sources.clone(),
                }
            }));
        }
        copies
    }

    /// The name a launch of `game` under `core` would give its saves; `None`: only its content could tell.
    fn save_name_under(&self, core: &CoreId, system: &SystemInfo, game: &Game) -> Option<String> {
        let prefs = cores_ui::preferences(&self.config.cores);
        let info = self.cores.manager().and_then(|m| m.info(core));
        let content = if is_m3u(&game.path) {
            GameContent::Files(vec![game.path.clone()])
        } else {
            let computer = system.kind == SystemKind::Computer;
            crate::computer::dos::game_content(game, computer, None)
        };
        let mut spec = naming_spec(core, Some(system), info.as_ref(), &content, &prefs);
        // As at the launch: the disks of a playlist of the player have its name.
        if let ContentSpec::Media { set, .. } = &mut spec
            && is_m3u(&game.path)
            && set.playlist.is_none()
        {
            *set = MediaSet {
                images: vec![game.path.clone()],
                ..set.clone()
            };
        }
        let saves = self.dirs.saves.join(core.as_str());
        let states = self.dirs.states.join(core.as_str());
        match preview_save_name(&identity_request_for(&spec, &saves, &states)) {
            SaveNamePreview::Name(name) => Some(name),
            SaveNamePreview::Homonym { save_name, .. } => Some(save_name),
            SaveNamePreview::Undecided { .. } => None,
        }
    }

    pub(super) fn infos_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::Infos(mut infos)) = self.dialog.take() else {
            return;
        };
        self.poll_sounds(&mut infos, ctx);
        self.poll_deletion(&mut infos, ctx);
        let l = lang::of(ctx);
        let focus = std::mem::take(&mut self.focus_dialog);
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut close = escape && infos.step.is_none();
        let mut open = None;
        let mut asked = None;
        let mut launch_with = false;
        egui::Modal::new(egui::Id::unique("library-infos")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(home_text::INFOS.get(l));
            if let Some(step) = &mut infos.step {
                let sounds = infos.arcade.as_ref().and_then(|a| a.sounds.as_ref());
                let name = sounds.map_or("", |s| &s.name);
                asked = draw_step(ui, step, name, focus, escape);
                return;
            }
            let lines = infos.lines(l);
            // The sounds, last line of the text, stay in sight below the list.
            let has_sounds = infos.arcade.as_ref().is_some_and(|a| a.sounds.is_some());
            let (list, below) = lines.split_at(lines.len() - usize::from(has_sounds));
            ScrollArea::vertical().max_height(LIST_H).show(ui, |ui| {
                for line in list {
                    ui.add(Label::new(line).wrap().selectable(true));
                }
                // Up and down are for the list: left and right go from button to button.
                for (key, step) in [(Key::ArrowUp, SCROLL_STEP), (Key::ArrowDown, -SCROLL_STEP)] {
                    if take_arrow(ui, key) {
                        ui.scroll_with_delta(vec2(0.0, step));
                    }
                }
            });
            for line in below {
                ui.add(Label::new(line).wrap().selectable(true));
            }
            if let Some(note) = &infos.note {
                ui.add_space(8.0);
                ui.add(Label::new(note.shown(l)).wrap().selectable(true));
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                crate::copyable::copy_button(ui, &lines.join("\n"));
                let mut stops = Vec::new();
                for copy in &infos.copies {
                    let button = ui.button(copy.label(l));
                    if button.clicked() {
                        asked = Some(Asked::AskDelete(copy.clone()));
                    }
                    stops.push(button);
                }
                if let Some(folder) = &infos.folder {
                    let button = ui.button(home_text::OPEN_GAME_FOLDER.get(l));
                    if button.clicked() {
                        open = Some(folder.clone());
                    }
                    stops.push(button);
                }
                // The menu of the card does not open with a pad.
                if infos.arcade.is_some() {
                    launch_with = ui.button(arcade_text::LAUNCH_WITH.get(l)).clicked();
                    if has_sounds && ui.button(arcade_text::ADD_SOUNDS.get(l)).clicked() {
                        asked = Some(Asked::Choose);
                    }
                }
                let button = ui.button(crate::help::text::CLOSE.get(l));
                if focus {
                    button.request_focus();
                }
                close |= button.clicked();
                stops.push(button);
                // These labels are long and the row wraps: with a pad, left and right are the only way there.
                if !infos.copies.is_empty() {
                    step_along(ui, &stops);
                }
            });
        });
        if launch_with {
            self.launch_with_from_infos(infos.game);
        } else if close || open.is_some() {
            self.focus = Some(Focus::Grid);
            // A game may wait for the end of this window.
            ctx.request_repaint();
        } else {
            if let Some(asked) = asked {
                self.answer(&mut infos, asked, ctx);
            }
            self.dialog = Some(Dialog::Infos(infos));
        }
        if let Some(folder) = open {
            self.open_folder(folder);
        }
    }

    /// « Lancer avec… » of the game of the window; nothing if the list does not show it any more.
    fn launch_with_from_infos(&mut self, game: GameId) {
        self.focus = Some(Focus::Grid);
        let shown = self.visible.iter().position(|&i| self.games[i].id == game);
        if let Some(position) = shown {
            self.selected = position;
            self.open_arcade_cores();
        }
    }

    fn answer(&mut self, infos: &mut Infos, asked: Asked, ctx: &egui::Context) {
        infos.step = match asked {
            Asked::AskDelete(copy) if copy.has_originals() => {
                infos.note = None;
                Some(Step::AskDelete(copy))
            }
            Asked::AskDelete(_) => {
                infos.note = Some(ORIGINAL_MISSING.into());
                None
            }
            // Off the window thread: it waits for another window that holds the copy, and it may be large.
            Asked::Delete(copy) if !self.capture => {
                let job = Job::spawn("delete-copy", notify(ctx), move |_, _| {
                    // Asked again here, the last moment before the deletion.
                    copy.has_originals()
                        .then(|| emu_runtime::delete_work_folder(&copy.saves_core_dir, &copy.dir))
                });
                Some(Step::Deleting(job))
            }
            Asked::Delete(_) => None,
            sounds => return self.answer_sounds(infos, sounds, ctx),
        };
        self.focus_dialog = true;
        ctx.request_repaint();
    }

    fn poll_deletion(&mut self, infos: &mut Infos, ctx: &egui::Context) {
        let Some(Step::Deleting(job)) = &mut infos.step else {
            return;
        };
        let done = job.poll().into_iter().find_map(|e| match e {
            JobEvent::Done(result) => Some(result),
            JobEvent::Progress(_) => None,
        });
        let note: Message = match done {
            None if !job.is_finished() => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            None => transfer_text::INTERRUPTED.into(),
            Some(None) => ORIGINAL_MISSING.into(),
            Some(Some(Err(error))) => {
                let note = self.for_user(&not_deleted(&error));
                tracing::warn!("{}", note.log());
                note
            }
            Some(Some(Ok(_))) => {
                tracing::info!("working copy deleted");
                COPY_DELETED.into()
            }
        };
        let game = self.games.iter().find(|g| g.id == infos.game);
        infos.copies = game.map_or_else(Vec::new, |g| self.kept_copies(g));
        infos.note = Some(note);
        infos.step = None;
        self.focus_dialog = true;
    }

    fn answer_sounds(&mut self, infos: &mut Infos, asked: Asked, ctx: &egui::Context) {
        infos.step = match asked {
            Asked::Back | Asked::AskDelete(_) | Asked::Delete(_) => None,
            Asked::Choose if self.capture => None,
            Asked::Choose => {
                infos.note = None;
                Some(Step::Choosing(self.sounds_picker()))
            }
            Asked::Copy(source, replace) => infos
                .arcade
                .as_ref()
                .and_then(|a| a.sounds.as_ref())
                .map(|sounds| {
                    let dest = sounds.dest.clone();
                    let from = source.clone();
                    let job = Job::spawn("arcade-sounds", notify(ctx), move |_, _| {
                        add_samples(&from, &dest, replace)
                    });
                    Step::Copying(job, source)
                }),
        };
        self.focus_dialog = true;
        ctx.request_repaint();
    }

    /// The window of the system, or the built-in browser where there is none.
    fn sounds_picker(&self) -> Picker {
        let title = arcade_text::ADD_SOUNDS.get(self.config.language());
        let browse_from = &self.custom_systems.browse_from;
        if browse_from.is_none() && file_picker::picker_backend() == PickerBackend::Native {
            let filters: &[(&str, &[&str])] = &[("ZIP", &["zip"])];
            return Picker::Native(file_picker::pick_file_in_background(title, filters));
        }
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        let start = browse_from
            .clone()
            .or(home.map(PathBuf::from))
            .unwrap_or_else(|| self.dirs.root.clone());
        Picker::Browser(FileBrowser::new(start, vec!["zip".to_owned()]))
    }

    /// What ran in the background is over: the next step, or how it ended.
    fn poll_sounds(&mut self, infos: &mut Infos, ctx: &egui::Context) {
        match &mut infos.step {
            Some(Step::Choosing(Picker::Native(chosen))) => match chosen.try_recv() {
                Ok(Some(source)) => self.answer_sounds(infos, Asked::Copy(source, false), ctx),
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.answer_sounds(infos, Asked::Back, ctx);
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            },
            Some(Step::Copying(job, source)) => {
                let done = job.poll().into_iter().find_map(|e| match e {
                    JobEvent::Done(result) => Some(result),
                    JobEvent::Progress(_) => None,
                });
                let note: Message = match done {
                    None if !job.is_finished() => return,
                    None => transfer_text::INTERRUPTED.into(),
                    Some(Err(SamplesError::Exists)) => {
                        infos.step = Some(Step::AskReplace(source.clone()));
                        self.focus_dialog = true;
                        return;
                    }
                    Some(Err(error)) => {
                        let note = Message::new(|l| arcade_text::sounds_refused(l, &error));
                        let note = self.for_user(&note);
                        tracing::warn!("sounds not added: {}", note.log());
                        note
                    }
                    Some(Ok(())) => {
                        if let Some(sounds) = infos.arcade.as_mut().and_then(|a| a.sounds.as_mut())
                        {
                            sounds.present = true;
                        }
                        arcade_text::SOUNDS_ADDED.into()
                    }
                };
                infos.note = Some(note);
                infos.step = None;
                self.focus_dialog = true;
            }
            _ => {}
        }
    }
}

/// Left and right from button to button, across the lines of a row. At the ends, egui goes on as usual.
fn step_along(ui: &Ui, stops: &[Response]) {
    let Some(at) = stops.iter().position(Response::has_focus) else {
        return;
    };
    let next = stops.get(at + 1);
    let previous = at.checked_sub(1).and_then(|i| stops.get(i));
    for (key, to) in [(Key::ArrowLeft, previous), (Key::ArrowRight, next)] {
        if let Some(button) = to
            && take_arrow(ui, key)
        {
            button.request_focus();
        }
    }
}

fn draw_step(ui: &mut Ui, step: &mut Step, name: &str, focus: bool, escape: bool) -> Option<Asked> {
    let l = lang::of(ui.ctx());
    if !matches!(step, Step::AskDelete(_) | Step::Deleting(_)) {
        ui.label(arcade_text::ADD_SOUNDS.get(l));
    }
    match step {
        // It has its own « Annuler », and takes Escape.
        Step::Choosing(Picker::Browser(browser)) => browser.show(ui).map(|outcome| match outcome {
            BrowserOutcome::Picked(source) => Asked::Copy(source, false),
            BrowserOutcome::Cancelled => Asked::Back,
        }),
        Step::Choosing(Picker::Native(_)) => {
            ui.label(arcade_text::SOUNDS_CHOOSING.get(l));
            let cancel = ui.button(text::LAUNCH_CANCEL.get(l));
            (cancel.clicked() || escape).then_some(Asked::Back)
        }
        Step::Copying(..) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(arcade_text::SOUNDS_COPYING.get(l));
            });
            None
        }
        Step::AskDelete(copy) => {
            ui.label(copy.label(l).trim_end_matches('…'));
            ui.add(Label::new(reset_confirm(copy.kind).get(l)).wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let cancel = ui.button(text::LAUNCH_CANCEL.get(l));
                if focus {
                    cancel.request_focus();
                }
                if ui.button(DELETE_COPY_YES.get(l)).clicked() {
                    Some(Asked::Delete(copy.clone()))
                } else {
                    (cancel.clicked() || escape).then_some(Asked::Back)
                }
            })
            .inner
        }
        Step::Deleting(_) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(DELETING_COPY.get(l));
            });
            None
        }
        Step::AskReplace(source) => {
            ui.label(arcade_text::sounds_there(l, &format!("{name}.zip")));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                // The safe answer first, with the keyboard.
                let cancel = ui.button(text::LAUNCH_CANCEL.get(l));
                if focus {
                    cancel.request_focus();
                }
                if ui.button(arcade_text::REPLACE.get(l)).clicked() {
                    Some(Asked::Copy(source.clone(), true))
                } else {
                    (cancel.clicked() || escape).then_some(Asked::Back)
                }
            })
            .inner
        }
    }
}
