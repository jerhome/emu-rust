//! Free BIOS (EmuTOS) on the cores screen and in the launch dialog (ADR 0015 §2): state, variant, install in a
//! background job, remove. Never downloads without a click. A file the user put there is only replaced after an
//! explicit confirmation (`ReplacePolicy::BackupAndReplace`, the old file is renamed, never deleted).

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Button, Color32, RichText, Ui};
use emu_assets::bios::{
    BiosError, BiosVariant, FreeBios, FreeBiosKind, FreeBiosManager, FreeBiosState, ReplacePolicy,
    builtin_free_bios,
};
use emu_assets::cores::FirmwareStatus;
use emu_assets::http::{HttpClient, HttpConfig, Progress};
use emu_assets::jobs::{Job, JobEvent};

use super::{DOWNLOAD_TIMEOUT, ERROR, GOOD, WARNING, text};
use crate::config::DataDirs;
use crate::lang::{self, Message};

/// Opens the free BIOS manager of the system directory (no network). Shared with the CLI.
pub fn open_free_bios_manager(dirs: &DataDirs) -> Result<Arc<FreeBiosManager>, Message> {
    let http = HttpClient::new(HttpConfig {
        timeout: DOWNLOAD_TIMEOUT,
        ..HttpConfig::default()
    })
    .map_err(|e| Message::new(|l| text::http_client_failed(l, &e)))?;
    FreeBiosManager::open(&dirs.system, http)
        .map(Arc::new)
        .map_err(|e| Message::new(|l| text::free_bios_failed(l, &e)))
}

struct Install {
    bios: usize,
    variant: String,
    job: Job<Result<PathBuf, BiosError>>,
    progress: Option<Progress>,
}

/// Outcome of a finished install, for the library (launch, saved variant).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BiosDone {
    pub bios: String,
    pub variant: String,
    pub ok: bool,
    pub error: Option<Message>,
}

pub(crate) struct BiosUi {
    manager: Option<Arc<FreeBiosManager>>,
    catalogue: Vec<FreeBios>,
    states: Vec<FreeBiosState>,
    /// Selected variant index per catalogue entry.
    selected: Vec<usize>,
    install: Option<Install>,
    confirm_replace: Option<usize>,
    /// The question has just been asked: « Non » takes the focus, once.
    focus_no: bool,
    messages: Vec<Option<(Message, Color32)>>,
    done: Vec<BiosDone>,
    dirty: bool,
    /// « Utiliser pour tous les jeux DOS » clicked: `(core, option, value)` for `[core_options]` (cores screen).
    pub(crate) use_for_all: Option<(String, String, String)>,
}

impl BiosUi {
    /// `preferred`: variant id from `[computer] emutos_variant` or the system language.
    pub(crate) fn new(manager: Option<Arc<FreeBiosManager>>, preferred: Option<&str>) -> Self {
        Self::for_locale(manager, preferred, sys_locale::get_locale().as_deref())
    }

    /// `locale`: language of the system, never the one of the interface.
    fn for_locale(
        manager: Option<Arc<FreeBiosManager>>,
        preferred: Option<&str>,
        locale: Option<&str>,
    ) -> Self {
        let catalogue = builtin_free_bios();
        let selected = catalogue
            .iter()
            .map(|b| {
                let wanted = preferred
                    .and_then(|id| b.variant(id))
                    .or_else(|| b.preferred_variant(locale));
                wanted
                    .and_then(|v| b.variants.iter().position(|x| x.id == v.id))
                    .unwrap_or(0)
            })
            .collect();
        let n = catalogue.len();
        Self {
            manager,
            catalogue,
            states: vec![FreeBiosState::Missing; n],
            selected,
            install: None,
            confirm_replace: None,
            focus_no: false,
            messages: vec![None; n],
            done: Vec::new(),
            dirty: true,
            use_for_all: None,
        }
    }

    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn refresh(&mut self) {
        if let Some(m) = &self.manager {
            self.states = self.catalogue.iter().map(|b| m.state(b)).collect();
        }
        self.dirty = false;
    }

    pub(crate) fn busy(&self) -> bool {
        self.install.is_some()
    }

    pub(crate) fn progress(&self) -> Option<Progress> {
        self.install.as_ref().and_then(|i| i.progress)
    }

    pub(crate) fn take_done(&mut self) -> Vec<BiosDone> {
        std::mem::take(&mut self.done)
    }

    /// Free BIOS that would satisfy a required BIOS file missing for a core of `system` (database name).
    pub(crate) fn for_missing(&self, system: &str, missing: &[FirmwareStatus]) -> Option<usize> {
        self.catalogue
            .iter()
            .position(|b| b.system == system && missing.iter().any(|f| f.spec.path == b.install_as))
    }

    pub(crate) fn bios(&self, i: usize) -> Option<&FreeBios> {
        self.catalogue.get(i)
    }

    fn variant(&self, i: usize) -> Option<&BiosVariant> {
        self.catalogue.get(i)?.variants.get(*self.selected.get(i)?)
    }

    /// Starts the download (worker thread); one install at a time.
    pub(crate) fn start_install(&mut self, i: usize, policy: ReplacePolicy, ctx: &egui::Context) {
        if self.install.is_some() {
            return;
        }
        let (Some(manager), Some(bios), Some(variant)) = (
            self.manager.clone(),
            self.catalogue.get(i).cloned(),
            self.variant(i).map(|v| v.id.clone()),
        ) else {
            return;
        };
        self.messages[i] = None;
        let ctx = ctx.clone();
        let target = variant.clone();
        let job = Job::spawn(
            &format!("bios-{}", bios.id),
            Arc::new(move || ctx.request_repaint()),
            move |progress, cancel| manager.install(&bios, &target, policy, progress, cancel),
        );
        self.install = Some(Install {
            bios: i,
            variant,
            job,
            progress: None,
        });
    }

    pub(crate) fn cancel(&mut self) {
        if let Some(i) = &self.install {
            i.job.cancel();
        }
    }

    pub(crate) fn poll(&mut self) {
        let Some(install) = &mut self.install else {
            return;
        };
        let mut result = None;
        for ev in install.job.poll() {
            match ev {
                JobEvent::Progress(p) => install.progress = Some(p),
                JobEvent::Done(r) => result = Some(r),
            }
        }
        if result.is_none() && install.job.is_finished() {
            result = Some(Err(BiosError::Archive("task interrupted".into())));
        }
        let Some(result) = result else {
            return;
        };
        let Some(install) = self.install.take() else {
            return;
        };
        let i = install.bios;
        let id = self.catalogue[i].id.clone();
        let error = result
            .as_ref()
            .err()
            .map(|e| Message::new(|l| text::bios_error(l, e)));
        let soundfont = self.catalogue[i].kind == FreeBiosKind::SoundFont;
        self.messages[i] = Some(match &error {
            None if soundfont => (text::SOUNDFONT_INSTALLED_OK.into(), GOOD),
            None => (text::BIOS_INSTALLED_OK.into(), GOOD),
            Some(e) => (e.clone(), ERROR),
        });
        match &result {
            Ok(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                tracing::info!("free BIOS installed: {name}");
                // A new SoundFont is listed by dosbox_pure only once its MIDI cache is gone.
                if let Some(dir) = path.parent() {
                    crate::dos_launch::invalidate_core_caches(dir);
                }
            }
            Err(e) => tracing::warn!("installation of the free BIOS {id}: {e}"),
        }
        self.done.push(BiosDone {
            bios: id,
            variant: install.variant,
            ok: result.is_ok(),
            error,
        });
        self.dirty = true;
    }

    /// `< variante >` stepper (Left / Right, Enter); shared with the launch dialog.
    pub(crate) fn variant_picker(
        &mut self,
        ui: &mut Ui,
        i: usize,
        enabled: bool,
    ) -> egui::Response {
        let l = lang::of(ui.ctx());
        let label = self
            .variant(i)
            .map_or_else(String::new, |v| l.pick(&v.label).to_owned());
        let resp = ui.add_enabled(enabled, Button::new(format!("<  {label}  >")));
        let delta = crate::ui::stepper(ui, &resp);
        let n = self.catalogue.get(i).map_or(0, |b| b.variants.len());
        if delta != 0 && n > 0 {
            let cur = i64::try_from(self.selected[i]).unwrap_or(0);
            let next = (cur + i64::from(delta)).rem_euclid(i64::try_from(n).unwrap_or(1));
            self.selected[i] = usize::try_from(next).unwrap_or(0);
        }
        resp
    }

    /// Section of the cores screen.
    pub(crate) fn show(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let l = lang::of(ui.ctx());
        self.poll();
        if self.dirty {
            self.refresh();
            // The focus of a button that is gone moves in the next frame.
            ctx.request_repaint();
        }
        if self.catalogue.is_empty() || self.manager.is_none() {
            return;
        }
        ui.label(RichText::new(text::BIOS_SECTION.get(l)).strong());
        for i in 0..self.catalogue.len() {
            self.row(ui, ctx, i);
        }
        ui.label(RichText::new(text::bios_note(l)).small().weak());
    }

    fn row(&mut self, ui: &mut Ui, ctx: &egui::Context, i: usize) {
        let l = lang::of(ui.ctx());
        let bios = self.catalogue[i].clone();
        let state = self.states[i].clone();
        let busy = self.install.is_some();
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let soundfont = bios.kind == FreeBiosKind::SoundFont;
            if soundfont {
                ui.label(text::soundfont_header(
                    l,
                    &bios.name,
                    &bios.version,
                    &bios.license,
                    &bios.install_as,
                ));
            } else {
                ui.label(text::bios_header(
                    l,
                    &bios.name,
                    &bios.version,
                    &bios.license,
                    &bios.system,
                    &bios.install_as,
                ));
            }
            let (status, color) = match &state {
                FreeBiosState::Missing => (text::BIOS_MISSING.get(l).to_owned(), Color32::GRAY),
                FreeBiosState::Installed { variant } => (
                    text::bios_installed(
                        l,
                        &bios
                            .variant(variant)
                            .map_or_else(|| variant.clone(), |v| l.pick(&bios.label(v)).to_owned()),
                    ),
                    GOOD,
                ),
                FreeBiosState::UserFile { md5 } => {
                    match bios.variants.iter().find(|v| v.md5 == *md5) {
                        // A free image copied by hand: fine for the cores, just not managed here.
                        Some(v) => (text::bios_user_copy(l, l.pick(&bios.label(v))), GOOD),
                        None => (text::bios_user_file(l, &bios.install_as), WARNING),
                    }
                }
                FreeBiosState::Modified => (text::bios_modified(l, &bios.install_as), WARNING),
                FreeBiosState::Unreadable(e) => (text::bios_unreadable(l, e), ERROR),
            };
            ui.colored_label(color, status);
            if bios.variants.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.label(text::BIOS_VARIANT.get(l));
                    self.variant_picker(ui, i, !busy);
                });
            }
            if let Some(install) = self.install.as_ref().filter(|x| x.bios == i) {
                let progress = install.progress;
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if soundfont {
                        text::SOUNDFONT_INSTALLING.get(l)
                    } else {
                        text::BIOS_INSTALLING.get(l)
                    });
                    if let Some(p) = progress {
                        ui.label(text::progress(l, p.done, p.total));
                    }
                    if ui.button(text::CANCEL.get(l)).clicked() {
                        self.cancel();
                    }
                });
            } else if self.confirm_replace == Some(i) {
                ui.colored_label(
                    WARNING,
                    if soundfont {
                        text::SOUNDFONT_REPLACE_CONFIRM.get(l)
                    } else {
                        text::BIOS_REPLACE_CONFIRM.get(l)
                    },
                );
                ui.horizontal(|ui| {
                    let no = ui.button(text::CONFIRM_REMOVE_NO.get(l));
                    if std::mem::take(&mut self.focus_no) {
                        no.request_focus();
                    }
                    if no.clicked() {
                        self.confirm_replace = None;
                    }
                    if ui.button(text::BIOS_REPLACE_YES.get(l)).clicked() {
                        self.confirm_replace = None;
                        self.start_install(i, ReplacePolicy::BackupAndReplace, ctx);
                    }
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    let user_file = is_user_owned(&state);
                    let label = match state {
                        FreeBiosState::Missing => text::BIOS_INSTALL.get(l),
                        _ if user_file => text::BIOS_REPLACE.get(l),
                        _ => text::BIOS_REINSTALL.get(l),
                    };
                    if ui.add_enabled(!busy, Button::new(label)).clicked() {
                        if user_file {
                            self.ask_replace(i);
                        } else {
                            self.start_install(i, ReplacePolicy::Refuse, ctx);
                        }
                    }
                    let removable = matches!(state, FreeBiosState::Installed { .. });
                    if ui
                        .add_enabled(!busy && removable, Button::new(text::BIOS_REMOVE.get(l)))
                        .clicked()
                    {
                        self.remove(i);
                    }
                    if soundfont
                        && removable
                        && let Some(core) = dos_core_for(&bios.system)
                        && ui
                            .add_enabled(!busy, Button::new(text::SOUNDFONT_USE_FOR_ALL.get(l)))
                            .clicked()
                    {
                        self.use_for_all = Some((
                            core,
                            crate::computer::dos::MIDI_OPTION.to_owned(),
                            bios.install_as.clone(),
                        ));
                        self.messages[i] = Some((text::SOUNDFONT_USED_FOR_ALL.into(), GOOD));
                    }
                });
            }
            if let Some((msg, color)) = &self.messages[i] {
                ui.colored_label(*color, msg.shown(l));
            }
        });
    }

    fn ask_replace(&mut self, i: usize) {
        self.confirm_replace = Some(i);
        self.focus_no = true;
    }

    /// Quick (one file + the manifest): not worth a job. Disabled while an install holds the manager's lock.
    fn remove(&mut self, i: usize) {
        let Some(m) = &self.manager else {
            return;
        };
        self.messages[i] = Some(match m.remove(&self.catalogue[i]) {
            Ok(true) => (text::BIOS_REMOVED.into(), GOOD),
            Ok(false) => (text::BIOS_NOT_REMOVED.into(), WARNING),
            Err(e) => (Message::new(|l| text::bios_error(l, &e)), ERROR),
        });
        self.dirty = true;
    }
}

/// Core of `system` (libretro database name) whose MIDI option lists the SoundFont: the first core of the system
/// declaring the folder policy (dosbox_pure).
fn dos_core_for(system: &str) -> Option<String> {
    let prefs = emu_assets::cores::CorePreferences::builtin();
    prefs
        .for_system(system)
        .iter()
        .find(|c| prefs.folder_policy(c).is_some())
        .map(|c| c.as_str().to_owned())
}

/// A file the user may care about: replacing it needs confirmation and a backup (never `Refuse`-then-overwrite).
fn is_user_owned(state: &FreeBiosState) -> bool {
    matches!(
        state,
        FreeBiosState::UserFile { .. } | FreeBiosState::Modified | FreeBiosState::Unreadable(_)
    )
}

#[cfg(test)]
mod tests {
    use emu_assets::cores::{FirmwareSpec, FirmwareState};

    use super::*;

    fn missing(path: &str) -> FirmwareStatus {
        FirmwareStatus {
            spec: FirmwareSpec {
                path: path.into(),
                description: String::new(),
                optional: false,
                hash: None,
            },
            state: FirmwareState::Missing,
        }
    }

    #[test]
    fn modified_file_is_treated_as_the_users() {
        assert!(is_user_owned(&FreeBiosState::Modified));
        assert!(is_user_owned(&FreeBiosState::UserFile { md5: [0; 16] }));
        assert!(!is_user_owned(&FreeBiosState::Missing));
        assert!(!is_user_owned(&FreeBiosState::Installed {
            variant: "x".into()
        }));
    }

    #[test]
    fn emutos_is_offered_for_a_missing_tos_only() {
        let ui = BiosUi::new(None, Some("192de"));
        let i = ui.for_missing("Atari - ST", &[missing("tos.img")]).unwrap();
        assert_eq!(ui.bios(i).unwrap().id, "emutos");
        assert_eq!(ui.variant(i).unwrap().id, "192de");
        assert!(
            ui.for_missing("Atari - ST", &[missing("bios.rom")])
                .is_none()
        );
        assert!(
            ui.for_missing("Sega - Mega Drive - Genesis", &[missing("tos.img")])
                .is_none()
        );
        assert!(!ui.busy());
    }

    #[test]
    fn soundfont_is_offered_for_dos_only_as_a_free_resource() {
        let ui = BiosUi::new(None, None);
        let sf = ui
            .catalogue
            .iter()
            .find(|b| b.kind == FreeBiosKind::SoundFont)
            .expect("GeneralUser GS dans le catalogue");
        assert_eq!(sf.install_as, crate::computer::dos::SOUNDFONT_FILE);
        assert_eq!(dos_core_for(&sf.system).as_deref(), Some("dosbox_pure"));
        assert!(dos_core_for("Atari - ST").is_none());
        // Never proposed for a missing BIOS (it is not one).
        assert!(ui.for_missing("DOS", &[missing("tos.img")]).is_none());
    }

    #[test]
    fn unknown_preferred_variant_falls_back_to_the_catalogue() {
        let ui = BiosUi::new(None, Some("nope"));
        let i = ui.for_missing("Atari - ST", &[missing("tos.img")]).unwrap();
        assert!(ui.variant(i).is_some());
    }

    /// EmuTOS follows the language of the system: its keyboard is the one of the machine, not of the interface.
    #[test]
    fn emutos_ignores_the_language_of_the_interface() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = DataDirs::under(dir.path());
        for (locale, id) in [("fr-FR", "fr"), ("de-DE", "de"), ("en-US", "us")] {
            for lang in lang::Lang::ALL {
                let manager = open_free_bios_manager(&dirs).ok();
                let mut ui = BiosUi::for_locale(manager, None, Some(locale));
                let ctx = egui::Context::default();
                lang::set(&ctx, lang);
                let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
                    let ctx = root.ctx().clone();
                    ui.show(root, &ctx);
                });
                out.textures_delta.clear();
                let emutos = ui
                    .catalogue
                    .iter()
                    .position(|b| b.variants.len() > 1)
                    .unwrap();
                let chosen = ui.variant(emutos).unwrap().id.clone();
                assert!(chosen.ends_with(id), "{locale}, {lang:?}: {chosen}");
            }
        }
    }

    /// « Non » first, but the arrows must reach « Oui, remplacer ».
    #[test]
    fn the_replacement_can_be_confirmed_without_a_mouse() {
        let mut ui = BiosUi::new(None, None);
        ui.states[0] = FreeBiosState::Modified;
        let ctx = egui::Context::default();
        let run = |ui: &mut BiosUi, key: Option<egui::Key>| {
            let raw = egui::RawInput {
                focused: true,
                events: key
                    .map(|key| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                    .into_iter()
                    .collect(),
                ..egui::RawInput::default()
            };
            let mut out = ctx.run_ui(raw, |root| ui.row(root, &ctx, 0));
            out.textures_delta.clear();
            ctx.memory(|m| m.focused())
        };
        // Past the variant: « Remplacer ».
        for _ in 0..2 {
            run(&mut ui, Some(egui::Key::Tab));
        }
        run(&mut ui, Some(egui::Key::Enter));
        assert_eq!(ui.confirm_replace, Some(0));
        run(&mut ui, None);
        let no = run(&mut ui, None);
        assert!(no.is_some());
        run(&mut ui, Some(egui::Key::ArrowRight));
        let yes = run(&mut ui, None);
        assert!(yes.is_some() && yes != no, "the focus is taken back");
        run(&mut ui, Some(egui::Key::ArrowLeft));
        assert_eq!(run(&mut ui, None), no);
        run(&mut ui, Some(egui::Key::Enter));
        assert_eq!(ui.confirm_replace, None);
        // Asked again: « Non » again.
        ui.ask_replace(0);
        run(&mut ui, None);
        assert_eq!(run(&mut ui, None), no);
    }
}
