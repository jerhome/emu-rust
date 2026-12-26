//! « Infos » window of the selected game (8.3). The facts are read once, when it opens; the texts are made when they
//! are shown, so they follow the language. No full path, on screen or copied: only the button of the folder knows it.

use std::path::{Component, Path, PathBuf};

use egui::{Key, Label, ScrollArea, vec2};
use emu_library::{DiscRegion, Game, Identification};

use super::cd32x::{Cd32xMark, cd32x_mark};
use super::home::take_arrow;
use super::{Dialog, Focus, LibraryUi, home_text, text};
use crate::lang::{self, Lang};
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
    title: String,
    system: String,
    core: Option<InfosCore>,
    identification: Identification,
    region: Option<InfosRegion>,
    mark: Cd32xMark,
    files: Vec<InfosFile>,
    /// To open; never drawn nor copied.
    folder: Option<PathBuf>,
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
        Infos {
            title: sanitize_core_line(&game.title),
            system: sanitize_core_line(system.map_or(&game.system, |s| &s.name)),
            core,
            identification: game.identification,
            region,
            mark: cd32x_mark(game, &self.config.library.cd32x),
            files: files.collect(),
            folder: folder.filter(|_| !self.container).map(Path::to_owned),
        }
    }

    pub(super) fn infos_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::Infos(infos)) = &self.dialog else {
            return;
        };
        let l = lang::of(ctx);
        let focus = std::mem::take(&mut self.focus_dialog);
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut open = None;
        egui::Modal::new(egui::Id::unique("library-infos")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(home_text::INFOS.get(l));
            let lines = infos.lines(l);
            ScrollArea::vertical().max_height(LIST_H).show(ui, |ui| {
                for line in &lines {
                    ui.add(Label::new(line).wrap().selectable(true));
                }
                // The buttons are on one row: up and down are for the list.
                for (key, step) in [(Key::ArrowUp, SCROLL_STEP), (Key::ArrowDown, -SCROLL_STEP)] {
                    if take_arrow(ui, key) {
                        ui.scroll_with_delta(vec2(0.0, step));
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                crate::copyable::copy_button(ui, &lines.join("\n"));
                if let Some(folder) = &infos.folder
                    && ui.button(home_text::OPEN_GAME_FOLDER.get(l)).clicked()
                {
                    open = Some(folder.clone());
                }
                let button = ui.button(crate::help::text::CLOSE.get(l));
                if focus {
                    button.request_focus();
                }
                close |= button.clicked();
            });
        });
        if close || open.is_some() {
            self.dialog = None;
            self.focus = Some(Focus::Grid);
            // A game may wait for the end of this window.
            ctx.request_repaint();
        }
        if let Some(folder) = open {
            self.open_folder(folder);
        }
    }
}
