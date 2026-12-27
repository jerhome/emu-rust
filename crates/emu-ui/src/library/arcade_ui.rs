//! The choice of the core of the arcade games in the library: what [`super::arcade::pick_core`] needs, read again with the
//! list of games and each time a core may have changed.

use std::collections::BTreeMap;

use egui::Key;
use emu_assets::cores::CoreId;
use emu_library::{
    ARCADE_ID, ArcadeCheck, ArcadeGame, ArcadeStatus, Catalog, CustomSystemDraft, GameId,
    arcade_cores, write_custom,
};

use super::arcade::{
    ArcadePick, CoreOffer, PickReason, check_of, other_core, pick_core, shown_title,
};
use super::custom_launch::CustomDialog;
use super::{
    Dialog, Focus, LaunchArgs, LaunchRequest, Level, LibraryUi, arcade_text, disc_text, text,
};
use crate::lang::{self, Message, Tr};

/// « Lancer avec… », open on one game.
pub(super) struct CoreMenu {
    game: GameId,
    title: String,
    /// The cores of the machine, with what is known of each.
    rows: Vec<(CoreId, Message)>,
    /// Name of the core of the automatic choice.
    automatic: String,
    /// « Retenir pour ce jeu ».
    keep: bool,
}

/// One core in « Infos ».
pub(super) struct CoreReport {
    pub name: String,
    pub status: Option<ArcadeStatus>,
    pub installed: bool,
    pub kept: bool,
}

/// What « Infos » says of an arcade game.
pub(super) struct ArcadeReport {
    pub cores: Vec<CoreReport>,
    /// The core that plays the game, its name and what its list says.
    pub core: CoreId,
    pub name: String,
    pub check: Option<ArcadeCheck>,
}

#[derive(Default)]
pub(super) struct State {
    /// What the lists say of the arcade games and the cores the user keeps.
    games: BTreeMap<GameId, ArcadeGame>,
    machine: Vec<CoreId>,
    installed: Vec<CoreId>,
    preferred: Option<CoreId>,
}

/// The cores of the arcade machine, in the order of its definition; empty without one.
pub(super) fn machine_cores() -> Vec<CoreId> {
    let machine = emu_library::catalog().custom(ARCADE_ID);
    let cores = machine.map_or(&[][..], |m| m.cores.as_slice());
    cores.iter().filter_map(|c| CoreId::new(c)).collect()
}

impl LibraryUi {
    /// With the list of games, before [`Self::refresh_arcade`].
    pub(super) fn load_arcade_games(&mut self) {
        let Some(db) = &self.db else {
            self.arcade.games.clear();
            return;
        };
        match db.arcade_games() {
            Ok(games) => self.arcade.games = games,
            Err(e) => tracing::warn!("arcade games not read: {e}"),
        }
    }

    /// The cores and the titles that follow them. `true`: a title changed, the grid has to be sorted again.
    pub(super) fn refresh_arcade(&mut self) -> bool {
        if self.arcade.games.is_empty() {
            return false;
        }
        self.arcade.machine = machine_cores();
        self.arcade.preferred = self.explicit_core(ARCADE_ID);
        let manager = self.cores.manager();
        self.arcade.installed = manager.map_or_else(Vec::new, |m| {
            m.installed().into_iter().map(|c| c.id).collect()
        });
        let mut changed = false;
        for game in &mut self.games {
            let Some(arcade) = self.arcade.games.get(&game.id) else {
                continue;
            };
            let Some(pick) = self.arcade.pick(arcade) else {
                continue;
            };
            let title = shown_title(game, arcade, &pick.core);
            if title != game.title {
                game.title = title.to_owned();
                changed = true;
            }
        }
        changed
    }

    /// The core that plays `game`. `None`: not an arcade game.
    pub(super) fn arcade_pick(&self, game: GameId) -> Option<ArcadePick> {
        self.arcade.pick(self.arcade.games.get(&game)?)
    }

    /// What `core` does not find of `game`, when it is known.
    pub(super) fn arcade_problem(&self, game: GameId, core: &CoreId) -> Option<&ArcadeCheck> {
        check_of(self.arcade.games.get(&game)?, core)
            .filter(|c| arcade_text::mark(c.status).is_some())
    }

    /// Mark of the card of `game`.
    pub(super) fn arcade_mark(&self, game: GameId) -> Option<Tr> {
        let core = self.arcade_pick(game)?.core;
        arcade_text::mark(self.arcade_problem(game, &core)?.status)
    }

    /// For « Infos »: each core of the machine with what its list says, installed and kept, then the core that plays
    /// the game. That one is last among the rows when it is out of the machine. `None`: not an arcade game.
    pub(super) fn arcade_report(&self, game: GameId) -> Option<ArcadeReport> {
        let arcade = self.arcade.games.get(&game)?;
        let picked = self.arcade.pick(arcade)?.core;
        let mut cores = self.arcade.machine.clone();
        if !cores.contains(&picked) {
            cores.push(picked.clone());
        }
        let row = |core: &CoreId| CoreReport {
            name: self.core_name(core.as_str()),
            status: check_of(arcade, core).map(|c| c.status),
            installed: self.arcade.installed.contains(core),
            kept: arcade.kept_core.as_deref() == Some(core.as_str()),
        };
        Some(ArcadeReport {
            cores: cores.iter().map(row).collect(),
            name: self.core_name(picked.as_str()),
            check: check_of(arcade, &picked).cloned(),
            core: picked,
        })
    }

    /// The core of `args` cannot start at once (`installed` false, or out of the machine) and there is something to choose:
    /// `None` when the usual installation dialog is enough.
    pub(super) fn arcade_offer(
        &self,
        args: &LaunchArgs,
        core: &CoreId,
        installed: bool,
    ) -> Option<Dialog> {
        let pick = self.arcade_pick(args.game_id?)?;
        let automatic = args.core.is_none();
        let joins = automatic && !pick.in_machine;
        if installed && !joins {
            return None;
        }
        let arcade = &self.arcade;
        let preferred = arcade.preferred.as_ref();
        let other = other_core(&arcade.machine, &arcade.installed, preferred, core);
        if other.is_none() && !joins {
            return None;
        }
        let offer = CoreOffer {
            complete: automatic && pick.why == PickReason::Complete,
            installed,
            joins,
        };
        let name = self.core_name(core.as_str());
        Some(Dialog::Custom(CustomDialog::ArcadeCore {
            text: Message::new(|l| arcade_text::offer(l, &args.title, &name, offer)),
            args: Box::new(args.clone()),
            core: core.clone(),
            offer,
            other: other.map(|core| {
                let name = self.core_name(core.as_str());
                (core, name)
            }),
        }))
    }

    /// The launch of `args` with `core`, whatever the automatic choice, under the title that this core gives the game.
    pub(super) fn launch_with_core(&mut self, mut args: LaunchArgs, core: CoreId) {
        let game = self.games.iter().find(|g| Some(g.id) == args.game_id);
        if let Some(game) = game
            && let Some(arcade) = self.arcade.games.get(&game.id)
        {
            args.title = shown_title(game, arcade, &core).to_owned();
        }
        args.core = Some(core);
        self.launch(args);
    }

    /// The core offered by [`CustomDialog::ArcadeCore`] is accepted: it joins the machine, then the game starts, after
    /// the installation if there is one.
    pub(super) fn accept_arcade_core(
        &mut self,
        args: LaunchArgs,
        core: CoreId,
        offer: CoreOffer,
        ctx: &egui::Context,
    ) {
        if offer.joins && !self.join_arcade_machine(&core) {
            return;
        }
        if offer.installed {
            self.launch_with_core(args, core);
        } else if let Some(game) = args.game_id {
            self.install_for(core, game, ctx);
        }
    }

    /// `false`: the definition was not written, and the status line says why.
    fn join_arcade_machine(&mut self, core: &CoreId) -> bool {
        if self.capture || !self.switch_allows(ARCADE_ID) {
            return false;
        }
        let catalog = Catalog::load(&self.dirs.custom_systems).catalog;
        let Some(mut draft) = CustomSystemDraft::from_custom(&catalog, ARCADE_ID) else {
            self.set_status(disc_text::DEFINITION_GONE, Level::Warn);
            return false;
        };
        draft.cores = arcade_cores(&draft.cores, core.as_str());
        if let Err(e) = write_custom(&self.dirs.custom_systems, &draft, &catalog) {
            let why = Message::new(|l| text::custom_write_failed(l, &e.to_string()));
            self.set_status(why, Level::Warn);
            return false;
        }
        // An open form would otherwise write its old list back.
        if let Some(edit) = &mut self.custom_systems.edit
            && edit.draft.id == ARCADE_ID
        {
            edit.draft.cores = arcade_cores(&edit.draft.cores, core.as_str());
        }
        self.request_catalog_publication(None);
        true
    }

    /// « Lancer avec… » of the selected game; nothing for a game that is not an arcade one.
    pub(super) fn open_arcade_cores(&mut self) {
        let Some(game) = self.selected_game() else {
            return;
        };
        let Some(arcade) = self.arcade.games.get(&game.id) else {
            return;
        };
        let kept = arcade.kept_core.as_deref();
        let automatic = ArcadeGame {
            kept_core: None,
            ..arcade.clone()
        };
        let Some(automatic) = self.arcade.pick(&automatic) else {
            return;
        };
        let rows = self.arcade.machine.iter().map(|core| {
            let name = self.core_name(core.as_str());
            let status = check_of(arcade, core).map(|c| c.status);
            let installed = self.arcade.installed.contains(core);
            let kept = kept == Some(core.as_str());
            let line = Message::new(|l| arcade_text::core_line(l, &name, status, installed, kept));
            (core.clone(), line)
        });
        let choice = CoreMenu {
            game: game.id,
            title: game.title.clone(),
            rows: rows.collect(),
            automatic: self.core_name(automatic.core.as_str()),
            keep: false,
        };
        self.open_dialog(Dialog::ArcadeCores(Box::new(choice)));
    }

    pub(super) fn arcade_cores_dialog(&mut self, ctx: &egui::Context) {
        let l = lang::of(ctx);
        let Some(Dialog::ArcadeCores(menu)) = &mut self.dialog else {
            return;
        };
        let focus = std::mem::take(&mut self.focus_dialog);
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        // `Some(None)`: the automatic choice.
        let mut chosen: Option<Option<CoreId>> = None;
        egui::Modal::new(egui::Id::unique("library-arcade-cores")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(arcade_text::LAUNCH_WITH.get(l));
            ui.label(text::game_title(&menu.title));
            ui.add_space(8.0);
            for (i, (core, line)) in menu.rows.iter().enumerate() {
                let button = ui.button(line.shown(l));
                if focus && i == 0 {
                    button.request_focus();
                }
                if button.clicked() {
                    chosen = Some(Some(core.clone()));
                }
            }
            if ui
                .button(arcade_text::automatic(l, &menu.automatic))
                .clicked()
            {
                chosen = Some(None);
            }
            ui.add_space(8.0);
            ui.checkbox(&mut menu.keep, arcade_text::KEEP.get(l));
            super::weak(ui, arcade_text::SEPARATE_SAVES.get(l));
            ui.add_space(8.0);
            cancel |= ui.button(text::LAUNCH_CANCEL.get(l)).clicked();
        });
        if chosen.is_none() && !cancel {
            return;
        }
        let (game, keep) = (menu.game, menu.keep);
        self.dialog = None;
        self.focus = Some(Focus::Grid);
        if let Some(core) = chosen {
            self.launch_arcade_with(game, core, keep);
        }
    }

    /// `core`: `None` for the automatic choice, which forgets the kept core.
    fn launch_arcade_with(&mut self, game: GameId, core: Option<CoreId>, keep: bool) {
        let kept = self.arcade.games.get(&game).map(|g| g.kept_core.is_some());
        if keep || (core.is_none() && kept == Some(true)) {
            self.keep_arcade_core(game, core.as_ref().map(CoreId::as_str));
        }
        if let Some(game) = self.games.iter().find(|g| g.id == game).cloned() {
            self.launch_game_on(game, core);
        }
    }

    fn keep_arcade_core(&mut self, game: GameId, core: Option<&str>) {
        let Some(db) = self.db.as_mut().filter(|_| !self.capture) else {
            return;
        };
        if let Err(e) = db.set_arcade_core(game, core) {
            let why = Message::new(|l| text::db_error(l, &e.to_string()));
            self.set_status(why, Level::Error);
            return;
        }
        self.reload_games();
        self.covers.refresh();
    }

    /// What is missing for `request`, to say before the launch.
    pub(super) fn incomplete_arcade(&self, request: &LaunchRequest) -> Option<Message> {
        let check = self.arcade_problem(request.game?, &request.core)?;
        let core = self.core_name(request.core.as_str());
        Some(Message::new(|l| {
            arcade_text::incomplete(l, &request.title, &core, check)
        }))
    }
}

impl State {
    fn pick(&self, game: &ArcadeGame) -> Option<ArcadePick> {
        let preferred = self.preferred.as_ref();
        pick_core(game, &self.machine, &self.installed, preferred)
    }
}
