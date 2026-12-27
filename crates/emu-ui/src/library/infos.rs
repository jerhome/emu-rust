//! « Infos » window of the selected game (8.3). The facts are read once, when it opens; the texts are made when they
//! are shown, so they follow the language. No full path, on screen or copied: only the button of the folder knows it.

use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use egui::{Key, Label, ScrollArea, Ui, vec2};
use emu_assets::jobs::{Job, JobEvent};
use emu_library::{ArcadeStatus, DiscRegion, Game, GameId, Identification};

use super::arcade_samples::{SamplesError, add_samples, samples_path};
use super::arcade_ui::ArcadeReport;
use super::cd32x::{Cd32xMark, cd32x_mark};
use super::custom_systems::Picker;
use super::home::take_arrow;
use super::{Dialog, Focus, LibraryUi, arcade_text, home_text, notify, text, transfer_text};
use crate::file_picker::{self, BrowserOutcome, FileBrowser, PickerBackend};
use crate::lang::{self, Lang, Message};
use crate::ui::text::sanitize_core_line;

/// Taller, the list scrolls.
const LIST_H: f32 = 360.0;
/// One press of Up or Down in the list.
const SCROLL_STEP: f32 = 40.0;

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
    /// « Ajouter les sons… » under way.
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
    /// The archive chosen, while the question is asked.
    AskReplace(PathBuf),
}

/// What a button of the steps asks for.
enum Asked {
    Back,
    Choose,
    Copy(PathBuf, bool),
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
            step: None,
            note: None,
        }
    }

    pub(super) fn infos_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::Infos(mut infos)) = self.dialog.take() else {
            return;
        };
        self.poll_sounds(&mut infos, ctx);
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
                if let Some(folder) = &infos.folder
                    && ui.button(home_text::OPEN_GAME_FOLDER.get(l)).clicked()
                {
                    open = Some(folder.clone());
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
                self.answer_sounds(&mut infos, asked, ctx);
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

    fn answer_sounds(&mut self, infos: &mut Infos, asked: Asked, ctx: &egui::Context) {
        infos.step = match asked {
            Asked::Back => None,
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

fn draw_step(ui: &mut Ui, step: &mut Step, name: &str, focus: bool, escape: bool) -> Option<Asked> {
    let l = lang::of(ui.ctx());
    ui.label(arcade_text::ADD_SOUNDS.get(l));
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
