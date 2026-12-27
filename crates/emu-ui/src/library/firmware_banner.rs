//! « Fichier d'origine » banner of the selected game (design v7.5 §8, ADR 0023 §5): the core that would run it
//! needs, or works better with, a file the user must provide. State per file (absent, unexpected hash, not
//! verified) and benefit come from `emu_assets::cores::firmware_advice` (`cores.toml`, md5 of `firmware.toml`) or, for a custom system,
//! `firmware_advice_from_info` (the `.info` of the core, minus the files the user ignored). A machine with CDs added by
//! the user follows the rule of its launch instead (`missing_disc_bios`), and an arcade game played by a core with a list
//! has no banner.
//! Advice only: nothing is downloaded (ADR 0005), the button opens the existing BIOS import. Computed once per
//! selected game, never per frame. The only notice of the library: nothing is announced « once
//! per core and file ».

use emu_assets::cores::{
    AdviceFile, AdviceNeed, CoreChoice, CoreId, CoreInfo, CoreManager, CorePreferences,
    FirmwareAdvice, FirmwareState, FirmwareVariant, firmware_advice, firmware_advice_from_info,
};
use emu_library::{Game, SystemKind};
use emu_runtime::{ContentSpec, SaveNamePreview, identity_request_for, preview_save_name};

use std::collections::BTreeMap;

use super::{LibraryUi, cd32x, disc_text, grid, text};
use crate::cores_ui;
use crate::game_options::{GameOptions, game_options_path};
use crate::lang::{Message, Tr};
use crate::launch_firmware::is_added_disc_machine;
use crate::launch_prepare::naming_spec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Banner {
    /// Headline: what the core needs and that emu-rust never downloads it.
    pub text: Message,
    /// One line per file: name, state, benefit.
    pub lines: Vec<Message>,
    /// At least one listed file is required (the launch will stop on the firmware dialog).
    pub required: bool,
    /// At least one required file is absent (present but not verified is not).
    pub missing: bool,
    /// First file to act on: hint of the import dialog.
    pub wanted: String,
}

fn actionable(f: &AdviceFile) -> bool {
    f.need == AdviceNeed::Required || f.state != FirmwareState::Unverified
}

/// `None` when no listed file needs an action (only « non vérifié » files that merely improve the core).
pub(crate) fn banner(advice: &FirmwareAdvice) -> Option<Banner> {
    let to_act: Vec<&AdviceFile> = advice.files.iter().filter(|f| actionable(f)).collect();
    let first = to_act.first()?;
    let required = to_act.iter().any(|f| f.need == AdviceNeed::Required);
    let names: Vec<String> = to_act.iter().map(|f| f.name.clone()).collect();
    Some(Banner {
        text: Message::new(|l| text::firmware_advice(l, &names, required)),
        lines: advice
            .files
            .iter()
            .map(|f| {
                Message::new(|l| {
                    text::firmware_advice_line(
                        l,
                        &f.name,
                        state_label(&f.state),
                        l.pick(&f.benefit),
                    )
                })
            })
            .collect(),
        required,
        missing: to_act
            .iter()
            .any(|f| f.need == AdviceNeed::Required && f.state == FirmwareState::Missing),
        wanted: first.name.clone(),
    })
}

fn state_label(state: &FirmwareState) -> Tr {
    match state {
        FirmwareState::Missing | FirmwareState::CoreFallback { .. } => text::FIRMWARE_STATE_MISSING,
        FirmwareState::WrongHash { .. } => text::FIRMWARE_STATE_WRONG,
        FirmwareState::Unreadable(_) => text::FIRMWARE_STATE_UNREADABLE,
        FirmwareState::Unverified => text::FIRMWARE_STATE_UNVERIFIED,
        FirmwareState::Ok | FirmwareState::Free { .. } | FirmwareState::Builtin { .. } => {
            text::FIRMWARE_STATE_OK
        }
    }
}

impl LibraryUi {
    /// Banner of the selected game, cached per game until [`Self::forget_firmware_banner`].
    pub(super) fn firmware_banner(&mut self) -> Option<Banner> {
        let game = self.selected_game()?.clone();
        if let Some((id, cached)) = &self.advice
            && *id == game.id
        {
            return cached.clone();
        }
        let computed = self.compute_banner(&game);
        self.advice = Some((game.id, computed.clone()));
        computed
    }

    /// Something may have changed (import, core installed, preferred core, CD 32X mark, core options of the game
    /// or global ones): compute again.
    pub(super) fn forget_firmware_banner(&mut self) {
        self.advice = None;
        if self.refresh_arcade() {
            self.refilter(self.selected_game().map(|g| g.id));
        }
    }

    /// Options of the game under `core`, under the name a launch would give it. Nothing is written: looking at a
    /// game, or trying it, must not register it in the registry of a core.
    pub(super) fn unregistered_game_options(
        &self,
        core: &CoreId,
        spec: &ContentSpec,
    ) -> GameOptions {
        let saves = self.dirs.saves.join(core.as_str());
        let states = self.dirs.states.join(core.as_str());
        let path = |name: &str| game_options_path(&self.dirs.game_options, core.as_str(), name);
        let file = match preview_save_name(&identity_request_for(spec, &saves, &states)) {
            SaveNamePreview::Name(name) => Some(path(&name)),
            SaveNamePreview::Homonym {
                save_name,
                inherits_from,
            } => {
                let own = path(&save_name);
                if own.exists() {
                    Some(own)
                } else {
                    inherits_from.map(|name| path(&name))
                }
            }
            SaveNamePreview::Undecided { likely } => likely.map(|name| path(&name)),
        };
        file.map(|f| GameOptions::load(&f).options)
            .unwrap_or_default()
    }

    /// The core that a launch of `game` would choose, and whether it is installed. `None`: no core is known for it.
    pub(super) fn game_core(&self, game: &Game) -> Option<(CoreId, bool)> {
        let manager = self.cores.manager()?;
        let prefs = cores_ui::preferences(&self.config.cores);
        self.chosen_core(game, manager, &prefs, &manager.infos())
    }

    fn chosen_core(
        &self,
        game: &Game,
        manager: &CoreManager,
        prefs: &CorePreferences,
        infos: &BTreeMap<CoreId, CoreInfo>,
    ) -> Option<(CoreId, bool)> {
        if let Some(pick) = self.arcade_pick(game.id) {
            return Some((pick.core, pick.installed));
        }
        let system = emu_library::system(&game.system)?;
        let installed: Vec<_> = manager.installed().into_iter().map(|c| c.id).collect();
        let explicit = self.explicit_core(&game.system);
        let needs = cores_ui::GameNeeds {
            needs_32x: cd32x::effective_needs_32x(game, &self.config.library.cd32x),
            explicit: explicit.as_ref(),
        };
        match cores_ui::choose_game_core(
            Some(system.core_key()),
            grid::launch_extension(game).as_deref(),
            &installed,
            infos,
            prefs,
            needs,
        ) {
            CoreChoice::Installed(id) => Some((id, true)),
            CoreChoice::Install(id) => Some((id, false)),
            CoreChoice::Unknown => None,
        }
    }

    fn compute_banner(&self, game: &Game) -> Option<Banner> {
        let manager = self.cores.manager()?;
        let prefs = cores_ui::preferences(&self.config.cores);
        let database = emu_library::system(&game.system).map(|s| s.core_key().to_owned())?;
        let infos = manager.infos();
        let (core, _) = self.chosen_core(game, manager, &prefs, &infos)?;
        let known = &self.known_firmware;
        let system = emu_library::system(&game.system)?;
        // The list says what each game lacks; the `.info` names the BIOS of every board.
        if system.is_arcade() && emu_library::arcade_source(core.as_str()).is_some() {
            return None;
        }
        if is_added_disc_machine(system) {
            let files = self.missing_disc_bios(&core, system)?;
            return Some(Banner {
                text: disc_text::NO_BIOS.into(),
                wanted: files.first()?.clone(),
                lines: vec![Message::new(|l| disc_text::accepted_files(l, &files))],
                required: false,
                missing: false,
            });
        }
        let advice = if system.is_custom() {
            // A core `cores.toml` does not list: its `.info` names the files; the user may have ignored some.
            let info = infos.get(&core)?;
            let ignored = emu_library::catalog()
                .custom(&system.id)
                .map_or(&[][..], |c| c.ignored_firmware.as_slice());
            firmware_advice_from_info(&core, info, ignored, &self.dirs.system, known)
        } else {
            // Variant and inputs of the launch: the same first file and core options.
            let content =
                crate::computer::dos::game_content(game, system.kind == SystemKind::Computer, None);
            let global = self.global_core_options(&core);
            // Only a model table (Amiga) depends on the game's options.
            let table = prefs.required_firmware(&core, &database);
            let kind = table.map(|r| r.variant);
            let options = if kind == Some(FirmwareVariant::Model) {
                let spec = naming_spec(&core, Some(system), infos.get(&core), &content, &prefs);
                self.unregistered_game_options(&core, &spec).core_options
            } else {
                BTreeMap::new()
            };
            // A folder's name is no region tag.
            let first_file = content
                .first()
                .filter(|_| !(kind == Some(FirmwareVariant::Region) && game.is_dir));
            let mut variant = crate::launch_firmware::table_variant(
                &prefs,
                &core,
                kind,
                first_file,
                game.region,
                &global,
                &options,
            );
            // A model without a Kickstart of its own (CD32): the launch takes the default of the table, whereas
            // an unknown region leaves every file of its table acceptable.
            if let Some(req) = table.filter(|r| r.variant == FirmwareVariant::Model)
                && !variant.as_ref().is_some_and(|v| req.files.contains_key(v))
            {
                variant = Some(req.default.clone());
            }
            firmware_advice(
                &prefs,
                &core,
                &database,
                variant.as_deref(),
                infos.get(&core),
                &self.dirs.system,
                known,
            )
        };
        match advice {
            Ok(advice) => banner(&advice?),
            Err(e) => {
                tracing::warn!("original files of {core}: {e}");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;
    use emu_assets::LocalizedText;

    fn advice(files: &[(&str, AdviceNeed, FirmwareState)]) -> FirmwareAdvice {
        FirmwareAdvice {
            core: CoreId::new("core").unwrap(),
            files: files
                .iter()
                .map(|(name, need, state)| AdviceFile {
                    name: (*name).into(),
                    need: *need,
                    benefit: LocalizedText::new("écran de démarrage", "startup screen"),
                    state: state.clone(),
                })
                .collect(),
        }
    }

    #[test]
    fn optional_file_says_better() {
        let b = banner(&advice(&[(
            "gba_bios.bin",
            AdviceNeed::Improves,
            FirmwareState::Missing,
        )]))
        .unwrap();
        assert!(!b.required);
        assert_eq!(b.wanted, "gba_bios.bin");
        assert!(
            b.text.shown(Lang::Fr).contains("fonctionne mieux avec"),
            "{:?}",
            b.text
        );
        assert!(b.text.shown(Lang::Fr).contains("gba_bios.bin"));
        assert!(b.text.shown(Lang::Fr).contains("ne le télécharge pas"));
        assert_eq!(b.lines.len(), 1);
        assert!(
            b.lines[0].shown(Lang::Fr).contains("absent")
                && b.lines[0].shown(Lang::Fr).contains("écran de démarrage")
        );
    }

    #[test]
    fn required_file_says_needs() {
        let b = banner(&advice(&[
            (
                "bios_CD_E.bin",
                AdviceNeed::Required,
                FirmwareState::Missing,
            ),
            (
                "bios_CD_U.bin",
                AdviceNeed::Required,
                FirmwareState::Missing,
            ),
        ]))
        .unwrap();
        assert!(b.required);
        assert!(b.text.shown(Lang::Fr).contains("exige"), "{:?}", b.text);
        assert!(
            b.text.shown(Lang::Fr).contains("l'un de ces fichiers"),
            "{:?}",
            b.text
        );
        assert!(
            b.text
                .shown(Lang::Fr)
                .contains("bios_CD_E.bin, bios_CD_U.bin")
        );
    }

    #[test]
    fn only_an_absent_required_file_is_missing() {
        use AdviceNeed::{Improves, Required};
        for (need, state, missing) in [
            (Required, FirmwareState::Missing, true),
            (Required, FirmwareState::Unverified, false),
            (Required, FirmwareState::WrongHash { md5: [0; 16] }, false),
            (Improves, FirmwareState::Missing, false),
        ] {
            let b = banner(&advice(&[("a.bin", need, state.clone())])).unwrap();
            assert_eq!(b.missing, missing, "{need:?} {state:?}");
        }
    }

    #[test]
    fn wrong_md5_and_unverified_files_are_told_apart() {
        let b = banner(&advice(&[
            ("a.bin", AdviceNeed::Improves, FirmwareState::Unverified),
            (
                "b.bin",
                AdviceNeed::Improves,
                FirmwareState::WrongHash { md5: [0; 16] },
            ),
        ]))
        .unwrap();
        assert_eq!(b.wanted, "b.bin");
        assert!(!b.text.shown(Lang::Fr).contains("a.bin"), "{:?}", b.text);
        assert!(
            b.lines[0].shown(Lang::Fr).contains("non vérifié"),
            "{:?}",
            b.lines[0]
        );
        assert!(
            b.lines[1].shown(Lang::Fr).contains("empreinte inattendue"),
            "{:?}",
            b.lines[1]
        );
        // Only unverified files that improve the core: nothing to ask.
        assert_eq!(
            banner(&advice(&[(
                "a.bin",
                AdviceNeed::Improves,
                FirmwareState::Unverified
            )])),
            None
        );
    }
}
