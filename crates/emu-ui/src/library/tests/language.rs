//! The language of the interface: chosen in the wizard, in the settings and with the footer, kept, said when it cannot
//! be. Driven with the keys a pad also sends, but for Tab.

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use super::*;
use crate::gamepad::NavKey;
use crate::library::demo::Demo;
use crate::library::host::egui_key;
use crate::library::tidy::{Stage, exec};
use crate::library::worker::Task;
use crate::ui::language::LABEL;

const FOOTER: &str = "FR / EN";

/// A data root whose first start was in `lang`.
fn player(lang: Lang) -> Harness {
    let tmp = tempfile::tempdir().unwrap();
    let system = match lang {
        Lang::Fr => "fr-FR",
        Lang::En => "en-US",
    };
    let ui = started(tmp.path(), system, false);
    let ctx = egui::Context::default();
    crate::ui::apply_style(&ctx);
    let mut h = Harness { _tmp: tmp, ctx, ui };
    h.texts(Vec::new());
    h
}

impl Harness {
    fn use_button(&mut self, label: &str) {
        self.focus(label, &[Key::Tab]);
        self.activate();
    }

    fn activate(&mut self) {
        let key = egui_key(NavKey::Activate);
        for pressed in [true, false] {
            self.texts(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    /// Next start, on a system in the other language.
    fn restarted(self) -> (tempfile::TempDir, LibraryUi) {
        let system = match self.ui.config.language() {
            Lang::Fr => "en-US",
            Lang::En => "fr-FR",
        };
        drop(self.ui);
        let ui = started(self._tmp.path(), system, false);
        (self._tmp, ui)
    }
}

#[track_caller]
fn shows(h: &mut Harness, here: &str, gone: &str) {
    let texts = h.read();
    assert!(texts.contains(here), "{here}\n{texts}");
    assert!(!texts.contains(gone), "{gone}\n{texts}");
}

#[test]
fn every_step_of_the_wizard_offers_both_languages() {
    let mut h = player(Lang::En);
    h.ui.open_wizard();
    while let Some(step) = h.ui.wizard_step() {
        let texts = h.read();
        for text in [LABEL.get(Lang::En), "Français", "English"] {
            assert!(texts.contains(text), "{step:?}: {text}\n{texts}");
        }
        h.ui.wizard_nav(crate::library::wizard::WizardNav::Forward);
    }
}

#[test]
fn the_language_chosen_in_the_wizard_is_used_at_once_and_kept() {
    let mut h = player(Lang::Fr);
    h.ui.open_wizard();
    shows(&mut h, "Bienvenue dans emu-rust", "Welcome to emu-rust");
    h.use_button("English");
    shows(&mut h, "Welcome to emu-rust", "Bienvenue");
    assert!(h.ui.wizard_step().is_some(), "still at the same step");
    let (_tmp, ui) = h.restarted();
    assert_eq!(ui.config.language(), Lang::En);
}

#[test]
fn the_language_is_chosen_in_the_wizard_with_a_pad() {
    let mut h = player(Lang::En);
    h.ui.open_wizard();
    h.focus("Français", &[NavKey::Up, NavKey::Left].map(egui_key));
    h.activate();
    shows(&mut h, "Bienvenue dans emu-rust", "Welcome to emu-rust");
}

#[test]
fn the_language_chosen_in_the_settings_is_used_at_once_and_kept() {
    let mut h = player(Lang::Fr);
    h.ui.open_settings(SettingsTab::App);
    shows(
        &mut h,
        "Afficher le terminal (après redémarrage)",
        "Show the terminal",
    );
    h.use_button("English");
    shows(
        &mut h,
        "Show the terminal (after restart)",
        "Afficher le terminal",
    );
    let (_tmp, ui) = h.restarted();
    assert_eq!(ui.config.language(), Lang::En);
}

#[test]
fn the_footer_switches_to_the_other_language_and_back() {
    let mut h = player(Lang::Fr);
    h.ui.open_help(Some(crate::help::KEYBOARD));
    shows(&mut h, "Sommaire", "Contents");
    h.use_button(FOOTER);
    shows(&mut h, "Contents", "Sommaire");
    let section = &crate::help::manual(Lang::En).sections[h.ui.help.section];
    assert_eq!(section.anchor, crate::help::KEYBOARD, "same place");
    h.use_button(FOOTER);
    shows(&mut h, "Sommaire", "Contents");
    h.ui.set_page(Page::Home);
    h.use_button(FOOTER);
    assert_eq!(h.ui.status.as_ref().unwrap().0, "Settings saved.");
    let (_tmp, ui) = h.restarted();
    assert_eq!(ui.config.language(), Lang::En);
}

#[test]
fn a_locked_configuration_changes_language_for_this_session_and_says_so() {
    const BROKEN: &str = "[ui\nlanguage = ";
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("config.toml"), BROKEN).unwrap();
    let ui = started(tmp.path(), "en-US", false);
    assert!(ui.config.is_locked());
    let ctx = egui::Context::default();
    crate::ui::apply_style(&ctx);
    let mut h = Harness { _tmp: tmp, ctx, ui };
    h.ui.open_settings(SettingsTab::App);
    shows(&mut h, "Afficher le terminal", "Show the terminal");
    h.use_button("English");
    shows(&mut h, "Show the terminal", "Afficher le terminal");
    let (message, level) = h.ui.status.as_ref().unwrap();
    assert_eq!(message, text::LOCKED.get(Lang::En));
    assert!(matches!(level, Level::Warn));
    let file = h.ui.dirs.config_file.clone();
    assert_eq!(std::fs::read_to_string(file).unwrap(), BROKEN);
}

/// The configuration a game gives back brings the language chosen in its menu.
#[test]
fn the_language_chosen_in_game_is_the_one_of_the_library() {
    let mut h = player(Lang::Fr);
    shows(&mut h, "\nAide\n", "\nHelp\n");
    let mut config = h.ui.config.clone();
    config.ui.language = Some(Lang::En);
    h.ui.game_over(Some(config), None);
    shows(&mut h, "\nHelp\n", "\nAide\n");
}

/// The language is never a global of the process.
#[test]
fn two_languages_are_drawn_side_by_side() {
    let expected = |lang| match lang {
        Lang::Fr => ("Bienvenue dans emu-rust", "Welcome to emu-rust"),
        Lang::En => ("Welcome to emu-rust", "Bienvenue"),
    };
    let ((to_en, from_fr), (to_fr, from_en)) = (mpsc::channel(), mpsc::channel());
    let sides = [(Lang::Fr, to_en, from_en), (Lang::En, to_fr, from_fr)];
    std::thread::scope(|threads| {
        for (lang, ready, other) in sides {
            threads.spawn(move || {
                let mut h = player(lang);
                h.ui.open_wizard();
                let (here, gone) = expected(lang);
                ready.send(()).expect("the other language still runs");
                // An error, not an endless wait, when the other thread panicked.
                other.recv().expect("the other language started");
                for _ in 0..20 {
                    shows(&mut h, here, gone);
                }
            });
        }
    });
}

/// A run of the tidy page that reads `config.toml`, waits for the sender, then writes it with a preferred core more,
/// as a switch does.
fn background_run(h: &mut Harness, kind: exec::RunKind) -> mpsc::Sender<()> {
    let (finish, held) = mpsc::channel::<()>();
    let path = h.ui.dirs.config_file.clone();
    let task: exec::RunTask = Task::spawn("switch-test", Arc::new(|| {}), move |_, _| {
        let _ = held.recv();
        if kind != exec::RunKind::Tidy {
            let mut config = Config::load(&path).unwrap();
            let preferred = &mut config.cores.preferred;
            preferred.insert("snes".to_owned(), "bsnes".to_owned());
            config.save(&path).unwrap();
        }
        exec::Outcome::new(kind)
    });
    h.ui.tidy.stage = Stage::Running {
        task,
        progress: None,
        undo: false,
    };
    h.ui.set_page(Page::Tidy);
    finish
}

fn on_disk(h: &Harness) -> Config {
    Config::load(&h.ui.dirs.config_file).unwrap()
}

/// Waits for `done` to succeed; its error says where the test is stuck.
#[track_caller]
fn until(what: &str, mut done: impl FnMut() -> Result<(), String>) {
    // Generous: a slow disk on a CI runner once went past 20 s.
    let limit = Instant::now() + Duration::from_secs(60);
    while let Err(stuck) = done() {
        assert!(Instant::now() < limit, "{what}: {stuck}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The page shown and the stage of the tidy page.
fn place(h: &Harness) -> String {
    let stage = match h.ui.tidy.stage {
        Stage::Idle => "Idle",
        Stage::Analysing { .. } => "Analysing",
        Stage::Preview(_) => "Preview",
        Stage::SwitchAnalysing { .. } => "SwitchAnalysing",
        Stage::Switch(_) => "Switch",
        Stage::Failed(_) => "Failed",
        Stage::Running { .. } => "Running",
        Stage::Report(_) => "Report",
    };
    format!("page {:?}, tidy stage {stage}", h.ui.page)
}

#[track_caller]
fn until_report(h: &mut Harness) {
    until("the report", || {
        h.texts(Vec::new());
        match h.ui.tidy.stage {
            Stage::Report(_) => Ok(()),
            _ => Err(place(h)),
        }
    });
}

#[track_caller]
fn finished(h: &Harness, finish: &mpsc::Sender<()>) {
    finish.send(()).unwrap();
    until("the switch", || {
        let written = on_disk(h).cores.preferred.contains_key("snes");
        written
            .then_some(())
            .ok_or_else(|| format!("config.toml not written yet, {}", place(h)))
    });
}

/// English, and the core the switch wrote, on the disk and in the window.
#[track_caller]
fn nothing_lost(h: &Harness) {
    let config = on_disk(h);
    assert_eq!(config.language(), Lang::En);
    let core = config.cores.preferred.get("snes").map(String::as_str);
    assert_eq!(core, Some("bsnes"), "what the switch wrote");
    assert_eq!(h.ui.config, config);
}

#[test]
fn a_language_chosen_in_the_log_after_a_switch_keeps_what_it_wrote() {
    for leave in [false, true] {
        let mut h = player(Lang::Fr);
        let finish = background_run(&mut h, exec::RunKind::Switch);
        h.ui.open_journal();
        finished(&h, &finish);
        h.use_button(FOOTER);
        assert_eq!(h.ui.config.language(), Lang::En, "used at once");
        if leave {
            h.ui.finish_tidy_before_exit();
        } else {
            h.key(Key::Escape);
            until_report(&mut h);
        }
        nothing_lost(&h);
    }
}

#[test]
fn a_language_chosen_on_the_tidy_page_during_a_switch_keeps_what_it_writes() {
    // Before the switch writes, or in the frame that learns its end.
    for written in [false, true] {
        let mut h = player(Lang::Fr);
        let finish = background_run(&mut h, exec::RunKind::Switch);
        h.focus(FOOTER, &[Key::Tab]);
        if written {
            finished(&h, &finish);
        }
        h.activate();
        assert_eq!(h.ui.config.language(), Lang::En, "used at once");
        if !written {
            assert_eq!(on_disk(&h).language(), Lang::Fr, "the file is the switch's");
            finished(&h, &finish);
        }
        until_report(&mut h);
        nothing_lost(&h);
    }
}

#[test]
fn a_language_chosen_while_files_are_tidied_is_saved_after() {
    let mut h = player(Lang::Fr);
    let finish = background_run(&mut h, exec::RunKind::Tidy);
    h.use_button(FOOTER);
    finish.send(()).unwrap();
    until_report(&mut h);
    assert_eq!(on_disk(&h).language(), Lang::En);
}

#[test]
fn settings_not_saved_yet_are_before_a_run_that_reads_them_again() {
    let mut h = player(Lang::Fr);
    h.ui.set_page(Page::Settings);
    h.ui.config.library.scan_on_start = true;
    h.ui.settings.dirty = true;
    let ctx = h.ctx.clone();
    h.ui.start_end_run(&ctx);
    until_report(&mut h);
    assert!(on_disk(&h).library.scan_on_start && h.ui.config.library.scan_on_start);
}

/// Makes `config.toml` impossible to read and to write: a folder takes its place. Gives where the file went.
fn hide_config(h: &Harness) -> PathBuf {
    let file = &h.ui.dirs.config_file;
    let aside = file.with_extension("aside");
    std::fs::rename(file, &aside).unwrap();
    std::fs::create_dir(file).unwrap();
    aside
}

fn give_config_back(h: &Harness, aside: &Path) {
    let file = &h.ui.dirs.config_file;
    std::fs::remove_dir(file).unwrap();
    std::fs::rename(aside, file).unwrap();
}

#[test]
fn a_configuration_not_read_again_after_a_switch_is_never_written_over() {
    let mut h = player(Lang::Fr);
    let finish = background_run(&mut h, exec::RunKind::Switch);
    h.use_button(FOOTER);
    finished(&h, &finish);
    let aside = hide_config(&h);
    until_report(&mut h);
    // Read again before anything is written: still impossible, nothing is written and nothing is forgotten.
    let switched = std::fs::read(&aside).unwrap();
    h.ui.config.library.scan_on_start = true;
    assert!(!h.ui.save_config());
    assert!(matches!(h.ui.status, Some((_, Level::Warn))));
    give_config_back(&h, &aside);
    assert_eq!(
        std::fs::read(&h.ui.dirs.config_file).unwrap(),
        switched,
        "the file is the switch's"
    );
    assert!(h.ui.save_config());
    nothing_lost(&h);
    assert!(on_disk(&h).library.scan_on_start, "changed while unread");
}

/// The end of an undo that failed is not a change of the settings, though the file may be written.
#[test]
fn a_language_chosen_during_an_undo_keeps_what_it_wrote() {
    let mut h = player(Lang::Fr);
    let finish = background_run(&mut h, exec::RunKind::Undo);
    h.use_button(FOOTER);
    finished(&h, &finish);
    until_report(&mut h);
    nothing_lost(&h);
}

#[test]
fn the_settings_an_undo_wrote_before_it_failed_are_read() {
    let mut h = player(Lang::Fr);
    let finish = background_run(&mut h, exec::RunKind::Undo);
    finished(&h, &finish);
    until_report(&mut h);
    assert_eq!(h.ui.config, on_disk(&h));
}

/// A tidy that is refused, or ends in a panic, may have written them as well.
#[test]
fn the_settings_are_read_again_after_any_run() {
    let mut h = player(Lang::Fr);
    let finish = background_run(&mut h, exec::RunKind::Tidy);
    let mut written = on_disk(&h);
    let preferred = &mut written.cores.preferred;
    preferred.insert("snes".to_owned(), "bsnes".to_owned());
    written.save(&h.ui.dirs.config_file).unwrap();
    finish.send(()).unwrap();
    until_report(&mut h);
    assert_eq!(h.ui.config, written);
}

/// Reading it would fail for ever, and no game would start.
#[test]
fn a_locked_configuration_is_not_read_again() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("config.toml"), "[ui\n").unwrap();
    let ui = started(tmp.path(), "fr-FR", false);
    let ctx = egui::Context::default();
    crate::ui::apply_style(&ctx);
    let mut h = Harness { _tmp: tmp, ctx, ui };
    let finish = background_run(&mut h, exec::RunKind::Tidy);
    finish.send(()).unwrap();
    until_report(&mut h);
    assert!(h.ui.config.is_locked());
    assert_eq!(h.ui.load_unread_config(), Ok(()));
}

#[test]
fn settings_without_a_file_are_kept_after_a_run() {
    let mut h = player(Lang::En);
    std::fs::remove_file(&h.ui.dirs.config_file).unwrap();
    let before = h.ui.config.clone();
    assert_ne!(before, Config::default());
    let finish = background_run(&mut h, exec::RunKind::Tidy);
    finish.send(()).unwrap();
    until_report(&mut h);
    assert_eq!(h.ui.config, before);
}

/// The game would write the settings it is given over those of the switch.
#[test]
fn no_game_starts_with_the_settings_of_before_a_switch() {
    let mut h = player(Lang::Fr);
    let finish = background_run(&mut h, exec::RunKind::Switch);
    finished(&h, &finish);
    let aside = hide_config(&h);
    until_report(&mut h);
    h.ui.set_page(Page::Home);
    let refused = |h: &mut Harness| {
        in_both_languages(
            h,
            &[(
                "les réglages (config.toml) n'ont pas pu être relus",
                "the settings (config.toml) could not be read again",
            )],
        );
        h.key(Key::Escape);
        assert!(h.ui.dialog.is_none());
    };
    // Asked from the library.
    h.ui.launch_desktop("atarist");
    refused(&mut h);
    // Past every other gate: an install that ended, a dialog, a game to start again.
    let request = || LaunchRequest {
        game: None,
        title: "Dune".to_owned(),
        core: CoreId::new("snes9x").unwrap(),
        core_path: PathBuf::from("snes9x"),
        content: GameContent::Files(vec![PathBuf::from("Dune.sfc")]),
        computer: false,
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    };
    h.ui.events.push(LibraryEvent::Launch(Box::new(request())));
    assert!(h.frame(Vec::new()).is_empty());
    refused(&mut h);
    h.ui.restart(request());
    assert!(h.frame(Vec::new()).is_empty());
    refused(&mut h);

    give_config_back(&h, &aside);
    h.ui.events.push(LibraryEvent::Launch(Box::new(request())));
    assert_eq!(h.frame(Vec::new()).len(), 1);
    let core = h.ui.config.cores.preferred.get("snes").map(String::as_str);
    assert_eq!(core, Some("bsnes"), "with the settings of the switch");
}

#[test]
fn a_run_does_not_start_when_the_settings_cannot_be_saved_before_it() {
    let mut h = player(Lang::Fr);
    h.ui.set_page(Page::Settings);
    h.ui.settings.dirty = true;
    hide_config(&h);
    let ctx = h.ctx.clone();
    h.ui.start_end_run(&ctx);
    assert!(matches!(h.ui.tidy.stage, Stage::Idle), "not started");
    assert!(h.ui.settings.dirty, "still to save");
    assert!(matches!(h.ui.status, Some((_, Level::Warn))));
}

/// Shows the same screen in French, in English, then in French again: nothing of it is rebuilt in between.
#[track_caller]
fn in_both_languages(h: &mut Harness, texts: &[(&str, &str)]) {
    for lang in [Lang::Fr, Lang::En, Lang::Fr] {
        h.ui.config.ui.language = Some(lang);
        for (fr, en) in texts {
            match lang {
                Lang::Fr => shows(h, fr, en),
                Lang::En => shows(h, en, fr),
            }
        }
    }
}

#[test]
fn every_page_of_the_library_is_in_both_languages() {
    let mut h = harness(true);
    in_both_languages(
        &mut h,
        &[("Rechercher (/ ou Ctrl+F)", "Search (/ or Ctrl+F)")],
    );
    h.ui.set_page(Page::Tidy);
    h.ui.tidy.stage = Stage::Failed(crate::library::tidy::text::ANALYSIS_STOPPED.into());
    in_both_languages(
        &mut h,
        &[
            ("Ranger les ROMs", "Organize ROMs"),
            ("Analyse arrêtée.", "Analysis stopped."),
        ],
    );
    h.ui.open_custom_demo(Demo::SwitchPreview);
    in_both_languages(
        &mut h,
        &[(
            "Basculer vers le système officiel",
            "Switch to the official system",
        )],
    );
    let mut h = harness(true);
    h.ui.open_custom_demo(Demo::Settings);
    in_both_languages(
        &mut h,
        &[
            ("Systèmes en erreur", "Systems with errors"),
            ("Systèmes retirés", "Removed systems"),
        ],
    );
}

#[test]
fn an_open_banner_follows_the_language() {
    let mut h = harness(true);
    h.ui.open_custom_demo(Demo::Banner);
    h.ui.db_banner = Some(text::SCAN_STOPPED.into());
    in_both_languages(
        &mut h,
        &[
            ("Scan arrêté.", "Scan stopped."),
            ("officiellement.", "officially."),
        ],
    );
}

#[test]
fn an_open_dialog_follows_the_language() {
    let mut h = harness(true);
    open_megacd_dialog(&mut h, "Dune (Japan).cue", Some(DiscRegion::Japan));
    in_both_languages(
        &mut h,
        &[
            ("BIOS manquant", "Missing BIOS"),
            ("Sega CD, Japon", "Sega CD, Japan"),
        ],
    );
}

/// The button asked for by the remap page may be pressed while a switch rewrites the settings.
#[test]
fn a_controller_button_pressed_during_a_switch_is_kept() {
    let mut h = player(Lang::Fr);
    h.ui.open_settings(SettingsTab::Pads);
    h.ui.set_pad_status(true, vec![(0, "Pad".to_owned())]);
    h.use_button(text::PAD_REMAP_TITLE.get(Lang::Fr));
    h.use_button(text::PAD_REMAP_CHANGE.get(Lang::Fr));
    assert!(h.ui.pad_wants_learning());
    let finish = background_run(&mut h, exec::RunKind::Switch);
    h.ui.pad_learned(crate::gamepad::PadButton::L3);
    let bindings = h.ui.config.input.gamepad.bindings.clone();
    assert!(!bindings.is_empty(), "used at once");
    finished(&h, &finish);
    until_report(&mut h);
    assert_eq!(on_disk(&h).input.gamepad.bindings, bindings);
    assert_eq!(h.ui.config.input.gamepad.bindings, bindings);
}
