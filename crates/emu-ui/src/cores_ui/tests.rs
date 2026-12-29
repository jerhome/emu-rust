//! Screen and launch tests on temporary data directories (no network).

use std::fs;

use emu_assets::cores::{CoreChoice, CoreId, Platform};

use super::*;
use crate::lang::Lang;

fn id(s: &str) -> CoreId {
    CoreId::new(s).unwrap()
}

/// A data root with one manual core, one altered managed core (wrong SHA-256) and a `.info` with a required
/// BIOS. `None` on platforms without a buildbot path.
fn fixture() -> Option<(tempfile::TempDir, DataDirs)> {
    let platform = Platform::current()?;
    let tmp = tempfile::tempdir().unwrap();
    let dirs = DataDirs::under(tmp.path());
    dirs.create_all().unwrap();
    let ext = platform.library_extension();
    fs::write(dirs.cores.join(format!("handmade_libretro.{ext}")), b"x").unwrap();
    fs::write(
        dirs.cores.join(format!("gambatte_libretro.{ext}")),
        b"changed",
    )
    .unwrap();
    fs::write(
        dirs.cores.join("manifest.toml"),
        format!(
            "version = 1\n[cores.gambatte]\nfile = \"gambatte_libretro.{ext}\"\nurl = \"https://buildbot.libretro.com/x\"\n\
             date = \"2026-11-16\"\ncrc32 = \"e09352e9\"\nsha256 = \"{}\"\nsize = 7\ninstalled_unix = 1\npinned = false\n",
            "0".repeat(64)
        ),
    )
    .unwrap();
    let info = dirs.cores.join("info");
    fs::create_dir_all(&info).unwrap();
    fs::write(
        info.join("handmade_libretro.info"),
        "display_name = \"Handmade\"\ndatabase = \"Nintendo - Game Boy\"\nsupported_extensions = \"gb\"\n\
         firmware_count = 2\nfirmware0_desc = \"req\"\nfirmware0_path = \"req.bin\"\nfirmware0_opt = \"false\"\n\
         firmware1_desc = \"opt\"\nfirmware1_path = \"opt.bin\"\nfirmware1_opt = \"true\"\n",
    )
    .unwrap();
    Some((tmp, dirs))
}

fn ui_for(dirs: &DataDirs) -> CoresUi {
    CoresUi::open(dirs, &Config::default())
}

#[test]
fn altered_core_is_never_loaded() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let ui = ui_for(&dirs);
    let manager = ui.manager().unwrap();
    let check = prepare_launch(manager, &id("gambatte"));
    let LaunchCheck::Failed(CoreError::Tampered { .. }) = &check else {
        panic!("{check:?}");
    };
    assert!(
        check
            .blocking_message()
            .unwrap()
            .shown(crate::lang::Lang::Fr)
            .contains("Réinstaller")
    );
    // Not held in use: the user may reinstall it.
    assert!(manager.remove(&id("gambatte")).is_ok());
}

#[test]
fn required_firmware_asks_before_launching_and_holds_the_core() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let ui = ui_for(&dirs);
    let manager = ui.manager().unwrap();
    let check = prepare_launch(manager, &id("handmade"));
    let LaunchCheck::FirmwareMissing { missing, .. } = &check else {
        panic!("{check:?}");
    };
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].spec.path, "req.bin");
    assert!(matches!(
        manager.remove(&id("handmade")),
        Err(CoreError::InUse(_))
    ));
    release(manager);
    assert!(manager.remove(&id("handmade")).is_ok());
}

#[test]
fn plan_launch_picks_installed_proposes_or_gives_up() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let ui = ui_for(&dirs);
    let manager = ui.manager().unwrap();
    let prefs = preferences(&CoresConfig::default());
    // Mega Drive: nothing installed → install the recommended core.
    let check = plan_launch(
        manager,
        &prefs,
        Some("Sega - Mega Drive - Genesis"),
        Some("md"),
        GameNeeds::default(),
        None,
    );
    let LaunchCheck::NeedsInstall(core) = check else {
        panic!("{check:?}");
    };
    assert_eq!(core.as_str(), "genesis_plus_gx");
    // Unknown system and extension.
    let check = plan_launch(
        manager,
        &prefs,
        Some("Nowhere"),
        Some("zzz"),
        GameNeeds::default(),
        None,
    );
    assert!(matches!(check, LaunchCheck::NoCore));
    assert!(
        check
            .blocking_message()
            .unwrap()
            .shown(crate::lang::Lang::Fr)
            .contains("Aucun core")
    );
    // Game Boy: gambatte is installed but altered → refused, never silently replaced by another core.
    let check = plan_launch(
        manager,
        &prefs,
        Some("Nintendo - Game Boy"),
        Some("gb"),
        GameNeeds::default(),
        None,
    );
    assert!(matches!(
        check,
        LaunchCheck::Failed(CoreError::Tampered { .. })
    ));
    assert_eq!(
        emu_assets::cores::choose_core(
            Some("Nintendo - Game Boy"),
            None,
            &[id("gambatte")],
            &BTreeMap::new(),
            &prefs
        ),
        CoreChoice::Installed(id("gambatte"))
    );
}

const MEGACD: &str = "Sega - Mega-CD - Sega CD";

fn choose_megacd(installed: &[&str], prefs: &CorePreferences, needs: GameNeeds<'_>) -> CoreChoice {
    let installed: Vec<CoreId> = installed.iter().map(|c| id(c)).collect();
    choose_game_core(
        Some(MEGACD),
        Some("cue"),
        &installed,
        &BTreeMap::new(),
        prefs,
        needs,
    )
}

#[test]
fn disc_32x_gets_a_32x_core_other_megacd_games_unchanged() {
    let prefs = preferences(&CoresConfig::default());
    let cd32x = GameNeeds {
        needs_32x: true,
        explicit: None,
    };
    // picodrive missing: proposed for install even though genesis_plus_gx (Mega CD only) is there.
    assert_eq!(
        choose_megacd(&["genesis_plus_gx"], &prefs, cd32x),
        CoreChoice::Install(id("picodrive"))
    );
    assert_eq!(
        choose_megacd(&["genesis_plus_gx", "picodrive"], &prefs, cd32x),
        CoreChoice::Installed(id("picodrive"))
    );
    // An ordinary Mega CD game keeps the built-in order.
    assert_eq!(
        choose_megacd(
            &["genesis_plus_gx", "picodrive"],
            &prefs,
            GameNeeds::default()
        ),
        CoreChoice::Installed(id("genesis_plus_gx"))
    );
}

#[test]
fn disc_32x_honours_only_a_32x_capable_user_choice() {
    // The user prefers genesis_plus_gx for the Mega CD: overridden (warning in the log) for a 32X disc only.
    let gpgx = id("genesis_plus_gx");
    let mut config = CoresConfig::default();
    config.preferred.insert("megacd".into(), gpgx.to_string());
    let prefs = preferences(&config);
    let needs = GameNeeds {
        needs_32x: true,
        explicit: Some(&gpgx),
    };
    assert_eq!(
        choose_megacd(&["genesis_plus_gx", "picodrive"], &prefs, needs),
        CoreChoice::Installed(id("picodrive"))
    );
    // A capable explicit choice wins over the built-in 32X order.
    let handmade = id("handmade");
    let mut config = CoresConfig::default();
    config.preferred.insert("megacd".into(), "handmade".into());
    config.preferred.insert("32x".into(), "handmade".into());
    let prefs = preferences(&config);
    let needs = GameNeeds {
        needs_32x: true,
        explicit: Some(&handmade),
    };
    assert_eq!(
        choose_megacd(&["handmade", "picodrive"], &prefs, needs),
        CoreChoice::Installed(handmade.clone())
    );
    assert_eq!(
        choose_megacd(&["picodrive"], &prefs, needs),
        CoreChoice::Installed(id("picodrive"))
    );
}

#[test]
fn disc_32x_ignores_a_user_override_of_the_32x_list_without_32x() {
    let gpgx = id("genesis_plus_gx");
    let mut config = CoresConfig::default();
    config.preferred.insert("32x".into(), gpgx.to_string());
    let prefs = preferences(&config);
    let needs = GameNeeds {
        needs_32x: true,
        explicit: None,
    };
    assert_eq!(
        choose_megacd(&["genesis_plus_gx", "picodrive"], &prefs, needs),
        CoreChoice::Installed(id("picodrive"))
    );
    assert_eq!(
        choose_megacd(&["genesis_plus_gx"], &prefs, needs),
        CoreChoice::Install(id("picodrive"))
    );
}

#[test]
fn preferences_convert_library_ids_to_database_names() {
    let mut cfg = CoresConfig::default();
    cfg.preferred.insert("gb".into(), "sameboy".into());
    cfg.preferred.insert("nope".into(), "mgba".into());
    let prefs = preferences(&cfg);
    assert_eq!(
        prefs.for_system("Nintendo - Game Boy")[0].as_str(),
        "sameboy"
    );
}

/// Runs one egui pass of the screen headlessly.
fn pass(ctx: &egui::Context, ui: &mut CoresUi) -> Option<CoresEvent> {
    let mut event = None;
    let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
        event = ui.show(root);
    });
    out.textures_delta.clear();
    event
}

#[test]
fn screen_renders_rows_and_never_blocks() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let mut cores = ui_for(&dirs);
    let ctx = egui::Context::default();
    assert_eq!(pass(&ctx, &mut cores), None);
    let rows = cores.visible_rows();
    let state = |name: &str| rows.iter().find(|r| r.id.as_str() == name).unwrap().state;
    assert_eq!(state("gambatte"), CoreState::Tampered);
    assert_eq!(state("handmade"), CoreState::Manual);
    assert_eq!(state("snes9x"), CoreState::NotInstalled);
    // The in-use core cannot be changed from the screen.
    cores.set_in_use(Some(id("handmade")));
    assert!(
        cores
            .visible_rows()
            .iter()
            .any(|r| r.id.as_str() == "handmade" && r.in_use)
    );
    // Detail view lists the BIOS (and renders).
    cores.detail = Some(id("handmade"));
    assert_eq!(pass(&ctx, &mut cores), None);
}

#[test]
fn escape_closes_detail_then_leaves() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let mut cores = ui_for(&dirs);
    cores.detail = Some(id("handmade"));
    let ctx = egui::Context::default();
    let esc = || egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..egui::RawInput::default()
    };
    let run = |cores: &mut CoresUi| {
        let mut event = None;
        let mut out = ctx.run_ui(esc(), |root| event = cores.show(root));
        out.textures_delta.clear();
        event
    };
    assert_eq!(run(&mut cores), None);
    assert!(cores.detail.is_none());
    assert_eq!(run(&mut cores), Some(CoresEvent::Back));
}

#[test]
fn request_install_without_catalog_queues_and_checks_first() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    // An unusable source: the check fails fast without touching the real buildbot.
    let mut config = Config::default();
    config.cores.buildbot_url = Some("http://127.0.0.1:9".into());
    let mut cores = CoresUi::open(&dirs, &config);
    let ctx = egui::Context::default();
    cores.request_install(id("snes9x"), &ctx);
    assert_eq!(cores.queued, vec![id("snes9x")]);
    assert!(cores.refresh.is_some());
    // The UI thread never waits: poll until the failed job is reported, then the queue is dropped.
    for _ in 0..200 {
        let _ = pass(&ctx, &mut cores);
        if cores.refresh.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(cores.refresh.is_none());
    assert!(cores.queued.is_empty());
    assert!(cores.refresh_error.is_some());
    assert!(cores.installs.is_empty());
}

/// Runs frames until no manager operation is in flight.
fn settle(ctx: &egui::Context, cores: &mut CoresUi) {
    for _ in 0..200 {
        let _ = pass(ctx, cores);
        if cores.ops.is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("operation never finished");
}

#[test]
fn remove_and_pin_run_in_jobs() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let mut cores = ui_for(&dirs);
    let ctx = egui::Context::default();
    cores.apply(RowAction::Remove(id("handmade")), &ctx);
    assert!(
        cores.ops.contains_key(&id("handmade")),
        "job started, not run inline"
    );
    // Showing the screen with the operation in flight renders its state.
    let _ = pass(&ctx, &mut cores);
    settle(&ctx, &mut cores);
    assert!(
        !cores
            .manager()
            .unwrap()
            .installed()
            .iter()
            .any(|c| c.id.as_str() == "handmade")
    );
    assert!(cores.errors.is_empty());
    // A held core refuses the operation: the French message is kept on the row.
    cores.manager().unwrap().set_in_use(Some(id("gambatte")));
    cores.apply(RowAction::Remove(id("gambatte")), &ctx);
    settle(&ctx, &mut cores);
    assert!(
        cores.errors[&id("gambatte")]
            .shown(crate::lang::Lang::Fr)
            .contains("utilisation")
    );
}

#[test]
fn rollback_of_altered_core_offers_reinstall() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let platform = Platform::current().unwrap();
    fs::write(
        dirs.cores.join(format!(
            "gambatte_libretro.{}.prev",
            platform.library_extension()
        )),
        b"old",
    )
    .unwrap();
    let mut cores = ui_for(&dirs);
    let ctx = egui::Context::default();
    cores.apply(RowAction::Rollback(id("gambatte")), &ctx);
    settle(&ctx, &mut cores);
    assert!(cores.offer_reinstall.contains(&id("gambatte")));
    assert!(
        cores.errors[&id("gambatte")]
            .shown(crate::lang::Lang::Fr)
            .contains("Réinstaller")
    );
    // The row renders with the button; starting an install clears the offer.
    let _ = pass(&ctx, &mut cores);
    cores.apply(RowAction::Install(id("gambatte")), &ctx);
    assert!(cores.offer_reinstall.is_empty());
    for run in cores.installs.values() {
        run.job.cancel();
    }
}

#[test]
fn details_use_the_snapshot_firmware_not_a_per_frame_hash() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let mut cores = ui_for(&dirs);
    let ctx = egui::Context::default();
    let _ = pass(&ctx, &mut cores);
    cores.apply(RowAction::Details(id("handmade")), &ctx);
    let before: Vec<String> = cores
        .detail_firmware
        .iter()
        .map(|f| format!("{}:{:?}", f.spec.path, f.state))
        .collect();
    assert_eq!(before.len(), 2);
    assert!(before[0].contains("Missing"), "{before:?}");
    // The BIOS appears on disk: frames do not hash it again (refreshed with the snapshot only).
    fs::write(dirs.system.join("req.bin"), b"bios").unwrap();
    for _ in 0..3 {
        let _ = pass(&ctx, &mut cores);
    }
    let after: Vec<String> = cores
        .detail_firmware
        .iter()
        .map(|f| format!("{}:{:?}", f.spec.path, f.state))
        .collect();
    assert_eq!(before, after);
    cores.dirty = true;
    let _ = pass(&ctx, &mut cores);
    assert!(!format!("{:?}", cores.detail_firmware[0].state).contains("Missing"));
}

#[test]
fn escape_belongs_to_the_host_dialog() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let mut cores = ui_for(&dirs);
    let ctx = egui::Context::default();
    let esc = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..egui::RawInput::default()
    };
    cores.set_modal_open(true);
    let mut event = None;
    let mut out = ctx.run_ui(esc.clone(), |root| event = cores.show(root));
    out.textures_delta.clear();
    assert_eq!(event, None);
    cores.set_modal_open(false);
    let mut out = ctx.run_ui(esc, |root| event = cores.show(root));
    out.textures_delta.clear();
    assert_eq!(event, Some(CoresEvent::Back));
}

#[test]
fn core_choice_lists_single_core_systems_too() {
    let prefs = emu_assets::cores::CorePreferences::builtin();
    let systems = super::choice_systems(&prefs);
    let three_do = systems
        .iter()
        .find(|(s, _)| s.contains("3DO"))
        .expect("3DO listed");
    assert_eq!(three_do.1, [id("opera")]);
    assert!(systems.iter().any(|(_, c)| c.len() > 1), "choices kept");
}

/// Every text of `shape`.
fn walk(shape: &egui::Shape, text: &mut impl FnMut(&egui::epaint::TextShape)) {
    match shape {
        egui::Shape::Text(t) => text(t),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, text)),
        _ => {}
    }
}

/// Everything the screen shows in `lang`, one text per line.
fn drawn(ui: &mut CoresUi, lang: Lang) -> String {
    let ctx = egui::Context::default();
    lang::set(&ctx, lang);
    let mut texts = String::new();
    // The first frame of a window only measures it.
    for _ in 0..2 {
        texts.clear();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 4000.0),
            )),
            ..egui::RawInput::default()
        };
        let mut out = ctx.run_ui(raw, |root| {
            ui.show(root);
        });
        out.textures_delta.clear();
        for s in &out.shapes {
            walk(&s.shape, &mut |t| {
                texts.push_str(t.galley.text());
                texts.push('\n');
            });
        }
    }
    texts
}

#[test]
fn a_useless_line_of_the_preferred_cores_is_shown_in_the_language() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let mut config = Config::default();
    let preferred = &mut config.cores.preferred;
    preferred.insert("gb".into(), "sameboy".into());
    preferred.insert("nope".into(), "mgba".into());
    preferred.insert("snes".into(), "../evil".into());
    let mut cores = CoresUi::open(&dirs, &config);
    for (lang, system, core) in [
        (
            Lang::Fr,
            "système inconnu « nope »",
            "core invalide « ../evil » pour « snes »",
        ),
        (
            Lang::En,
            "unknown system \"nope\"",
            "invalid core name \"../evil\" for \"snes\"",
        ),
    ] {
        let texts = drawn(&mut cores, lang);
        assert!(texts.contains(system) && texts.contains(core), "{texts}");
        assert_eq!(texts.matches("[cores.preferred]").count(), 2, "{texts}");
    }
    // Corrected in the settings: said no more.
    cores.set_preferences(&Config::default().cores);
    assert!(!drawn(&mut cores, Lang::Fr).contains("[cores.preferred]"));
}

#[test]
fn the_states_of_a_bios_have_both_languages() {
    let label = emu_assets::LocalizedText::same("X");
    let states = [
        (FirmwareState::Ok, "présent", "present"),
        (FirmwareState::Missing, "manquant", "missing"),
        (
            FirmwareState::Unverified,
            "présent (non vérifiable)",
            "present (cannot be verified)",
        ),
        (
            FirmwareState::Unreadable("denied".into()),
            "illisible : denied",
            "unreadable: denied",
        ),
        (
            FirmwareState::Free {
                label: label.clone(),
            },
            "BIOS libre installé (X)",
            "free BIOS installed (X)",
        ),
        (
            FirmwareState::CoreFallback {
                label: label.clone(),
            },
            "absent : X utilisé à la place (original recommandé)",
            "missing: X used instead (original recommended)",
        ),
        (
            FirmwareState::Builtin { label },
            "intégré au core (X)",
            "built into the core (X)",
        ),
    ];
    for (state, fr, en) in states {
        assert_eq!(text::firmware_state(Lang::Fr, &state), fr);
        assert_eq!(text::firmware_state(Lang::En, &state), en);
    }
    let wrong = FirmwareState::WrongHash { md5: [0xab; 16] };
    let hex = "ab".repeat(16);
    assert_eq!(
        text::required_problem(Lang::Fr, "a.rom", &wrong),
        format!("a.rom : empreinte inattendue (md5 {hex})")
    );
    assert_eq!(
        text::required_problem(Lang::En, "a.rom", &wrong),
        format!("a.rom: unexpected hash (md5 {hex})")
    );
    // Checked against a sha1: the md5 of the file has nothing to be compared with.
    for (lang, said) in [
        (Lang::Fr, "empreinte inattendue"),
        (Lang::En, "unexpected hash"),
    ] {
        let line = text::firmware_detail_state(lang, "neocd.bin", &wrong, None, true);
        assert_eq!(line, said);
        let line = text::firmware_detail_state(lang, "neocd.bin", &wrong, None, false);
        assert_eq!(line, format!("{said} (md5 {hex})"));
    }
}

/// The name of the tab as drawn: with its signal, when it has one.
fn tab_label(texts: &str, name: &str) -> String {
    let mut lines = texts.lines();
    let found = lines.find(|t| *t == name || t.starts_with(&format!("{name} ⚠")));
    found
        .unwrap_or_else(|| panic!("{name}\n{texts}"))
        .to_owned()
}

#[test]
fn a_missing_bios_is_signalled_listed_and_gone_once_imported() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let mut cores = ui_for(&dirs);
    for (lang, title, line) in [
        (
            Lang::Fr,
            "BIOS obligatoires manquants",
            "req.bin : demandé par Handmade",
        ),
        (
            Lang::En,
            "Missing required BIOS files",
            "req.bin: required by Handmade",
        ),
    ] {
        cores.tab = CoresTab::Cores;
        let texts = drawn(&mut cores, lang);
        assert_eq!(tab_label(&texts, "BIOS"), "BIOS ⚠ 1", "optional: not one");
        assert!(!texts.contains(line), "{texts}");
        cores.tab = CoresTab::Bios;
        let texts = drawn(&mut cores, lang);
        assert!(texts.contains(title) && texts.contains(line), "{texts}");
    }
    fs::write(dirs.system.join("req.bin"), b"bios").unwrap();
    // What the library does after an import.
    cores.mark_dirty();
    let texts = drawn(&mut cores, Lang::Fr);
    assert_eq!(tab_label(&texts, "BIOS"), "BIOS");
    assert!(!texts.contains("BIOS obligatoires manquants"), "{texts}");
}

#[test]
fn the_import_of_a_missing_bios_starts_from_its_line() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let mut cores = ui_for(&dirs);
    cores.tab = CoresTab::Bios;
    cores.import.force_builtin_browser(dirs.system.clone());
    let ctx = egui::Context::default();
    let key = |key, modifiers| egui::RawInput {
        focused: true,
        events: vec![key_event(key, modifiers)],
        ..egui::RawInput::default()
    };
    let mut run = |raw| {
        let mut out = ctx.run_ui(raw, |root| {
            cores.show(root);
        });
        out.textures_delta.clear();
    };
    run(egui::RawInput::default());
    // Round the tabs, then down: the first widget of the tab is the button.
    for _ in 0..3 {
        run(key(egui::Key::Tab, egui::Modifiers::CTRL));
    }
    run(key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    run(key(egui::Key::Enter, egui::Modifiers::NONE));
    assert!(cores.import.is_active());
}

#[test]
fn a_better_core_is_signalled_until_it_is_chosen() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let ext = Platform::current().unwrap().library_extension();
    fs::write(dirs.cores.join(format!("puae_libretro.{ext}")), b"x").unwrap();
    let mut config = Config::default();
    let mut cores = ui_for(&dirs);
    cores.platform = Some(Platform::MacosX86_64);
    cores.tab = CoresTab::PerSystem;
    for (lang, name, advice) in [
        (
            Lang::Fr,
            "Core par système",
            "Un core plus adapté à cet ordinateur est conseillé.",
        ),
        (
            Lang::En,
            "Core for each system",
            "A core better suited to this computer is recommended.",
        ),
    ] {
        let texts = drawn(&mut cores, lang);
        assert_eq!(tab_label(&texts, name), format!("{name} ⚠ 1"));
        assert_eq!(texts.matches(advice).count(), 1, "{texts}");
    }
    let amiga = emu_library::systems()
        .iter()
        .find(|s| {
            let cores = cores.prefs.for_system(s.core_key());
            cores.contains(&id("puae2021"))
        })
        .unwrap();
    let preferred = &mut config.cores.preferred;
    preferred.insert(amiga.id.clone(), "puae2021".to_owned());
    cores.set_preferences(&config.cores);
    let texts = drawn(&mut cores, Lang::Fr);
    assert_eq!(tab_label(&texts, "Core par système"), "Core par système");
    assert!(!texts.contains("plus adapté"), "{texts}");
}

#[test]
fn details_and_the_add_view_replace_the_tabs() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let ctx = egui::Context::default();
    let next = || egui::RawInput {
        focused: true,
        events: vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        }],
        ..egui::RawInput::default()
    };
    for add in [false, true] {
        let mut cores = ui_for(&dirs);
        if add {
            cores.open_add();
        } else {
            cores.detail = Some(id("handmade"));
        }
        assert!(!drawn(&mut cores, Lang::Fr).contains("Core par système"));
        let mut out = ctx.run_ui(next(), |root| {
            cores.show(root);
        });
        out.textures_delta.clear();
        assert_eq!(cores.tab, CoresTab::Cores, "the keys are inert");
        // A link to a tab shows it.
        cores.show_tabs();
        assert!(drawn(&mut cores, Lang::Fr).contains("Core par système"));
    }
}

#[test]
fn back_from_the_details_comes_back_to_the_tabs_with_a_focus() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let mut cores = ui_for(&dirs);
    cores.detail = Some(id("handmade"));
    let ctx = egui::Context::default();
    let mut run = |events| {
        let raw = egui::RawInput {
            focused: true,
            events,
            ..egui::RawInput::default()
        };
        let mut event = None;
        let mut out = ctx.run_ui(raw, |root| event = cores.show(root).or(event.take()));
        out.textures_delta.clear();
        event
    };
    run(Vec::new());
    run(Vec::new());
    // The first focus of the page is « Retour ».
    let enter = egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    assert_eq!(run(vec![enter]), Some(CoresEvent::Back));
    ctx.memory_mut(|m| m.surrender_focus(m.focused().unwrap()));
    run(Vec::new());
    assert!(ctx.memory(|m| m.focused()).is_some());
    assert!(drawn(&mut cores, Lang::Fr).contains("Core par système"));
}

/// A pad with neither L1 nor R1 needs a focus to move from.
#[test]
fn the_tab_takes_the_focus_of_a_button_that_is_gone() {
    let Some((_tmp, dirs)) = fixture() else {
        return;
    };
    let ext = Platform::current().unwrap().library_extension();
    // The first button of each tab: « Installer cap32 », « Importer… » of `req.bin`.
    let installed = dirs.cores.join(format!("cap32_libretro.{ext}"));
    for (tab, file, before) in [
        (CoresTab::PerSystem, installed, CoresTab::Cores),
        (
            CoresTab::Bios,
            dirs.system.join("req.bin"),
            CoresTab::PerSystem,
        ),
    ] {
        let mut cores = ui_for(&dirs);
        let ctx = egui::Context::default();
        let run = |cores: &mut CoresUi, press: Option<(egui::Key, egui::Modifiers)>| {
            let raw = egui::RawInput {
                focused: true,
                events: press
                    .map(|(key, modifiers)| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    })
                    .into_iter()
                    .collect(),
                ..egui::RawInput::default()
            };
            let mut out = ctx.run_ui(raw, |root| {
                cores.show(root);
            });
            out.textures_delta.clear();
            ctx.memory(|m| m.focused())
        };
        run(&mut cores, None);
        let next = Some((egui::Key::Tab, egui::Modifiers::CTRL));
        while cores.tab != tab {
            run(&mut cores, next);
        }
        let on_tab = run(&mut cores, None);
        run(
            &mut cores,
            Some((egui::Key::ArrowDown, egui::Modifiers::NONE)),
        );
        let button = run(&mut cores, None);
        assert!(button.is_some() && button != on_tab, "{tab:?}");
        fs::write(file, b"x").unwrap();
        cores.mark_dirty();
        for _ in 0..3 {
            run(&mut cores, None);
        }
        assert_eq!(run(&mut cores, None), on_tab, "{tab:?}");
        run(
            &mut cores,
            Some((egui::Key::ArrowLeft, egui::Modifiers::NONE)),
        );
        assert_eq!(cores.tab, before);
    }
}

/// The `fixture` plus 40 optional BIOS on the manual core. `verified`: all present and matching, so that no line
/// has a button.
fn long_details(verified: bool) -> Option<(tempfile::TempDir, DataDirs)> {
    let (tmp, dirs) = fixture()?;
    let mut info = String::from(
        "display_name = \"Handmade\"\ndatabase = \"Nintendo - Game Boy\"\nfirmware_count = 40\n",
    );
    let mut notes = Vec::new();
    for i in 0..40 {
        info.push_str(&format!(
            "firmware{i}_desc = \"bios\"\nfirmware{i}_path = \"bios{i:02}.bin\"\nfirmware{i}_opt = \"true\"\n"
        ));
        // MD5 of `x`.
        notes.push(format!(
            "(!) bios{i:02}.bin (md5): 9dd4e461268c8034f5c8564e155c67a6"
        ));
        if verified {
            fs::write(dirs.system.join(format!("bios{i:02}.bin")), b"x").unwrap();
        }
    }
    info.push_str(&format!("notes = \"{}\"\n", notes.join("|")));
    fs::write(dirs.cores.join("info").join("handmade_libretro.info"), info).unwrap();
    Some((tmp, dirs))
}

const LAST_BIOS: &str = "bios39.bin";

/// One frame of the screen and of its import dialog, as the library draws them, in a window of `size`. Returns the
/// texts really on screen (whole, inside their clip), and `END …` for those whose last line is.
pub(super) fn frame_in(
    size: egui::Vec2,
    ctx: &egui::Context,
    cores: &mut CoresUi,
    events: Vec<egui::Event>,
) -> Vec<String> {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    let raw = egui::RawInput {
        focused: true,
        screen_rect: Some(screen),
        events,
        ..egui::RawInput::default()
    };
    let mut out = ctx.run_ui(raw, |root| {
        cores.show(root);
        if cores.import.is_active()
            && let Some(closed) = cores.import.show(root.ctx())
            && closed.installed
        {
            cores.mark_dirty();
        }
    });
    out.textures_delta.clear();
    let mut texts = Vec::new();
    for s in &out.shapes {
        let clip = s.clip_rect.intersect(screen).expand(1.0);
        walk(&s.shape, &mut |t| {
            let r = t.visual_bounding_rect();
            if clip.contains_rect(r) {
                texts.push(t.galley.text().to_owned());
            }
            if clip.contains(r.left_bottom()) {
                texts.push(format!("END {}", t.galley.text()));
            }
        });
    }
    texts
}

/// A low window, wide enough for one row of header buttons.
pub(super) const LOW: egui::Vec2 = egui::vec2(1100.0, 450.0);

pub(super) fn frame(
    ctx: &egui::Context,
    cores: &mut CoresUi,
    events: Vec<egui::Event>,
) -> Vec<String> {
    frame_in(LOW, ctx, cores, events)
}

fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

pub(super) fn press(key: egui::Key) -> egui::Event {
    key_event(key, egui::Modifiers::NONE)
}

pub(super) fn wheel(dy: f32) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 160.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, dy),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        },
    ]
}

/// Lets a scroll or a focus move finish.
pub(super) fn settled(ctx: &egui::Context, cores: &mut CoresUi) -> Vec<String> {
    for _ in 0..30 {
        frame(ctx, cores, Vec::new());
    }
    frame(ctx, cores, Vec::new())
}

pub(super) fn sees(texts: &[String], wanted: &str) -> bool {
    texts.iter().any(|t| t == wanted)
}

fn details_of(dirs: &DataDirs, ctx: &egui::Context) -> (CoresUi, Vec<String>) {
    let mut cores = ui_for(dirs);
    cores.detail = Some(id("handmade"));
    let texts = settled(ctx, &mut cores);
    (cores, texts)
}

fn assert_header(texts: &[String]) {
    assert!(sees(texts, text::DETAIL_CLOSE.get(Lang::Fr)), "{texts:?}");
    assert!(sees(texts, "Handmade"), "{texts:?}");
    assert!(sees(texts, text::NAV_HINT.get(Lang::Fr)), "{texts:?}");
}

#[test]
fn long_details_scroll_with_the_wheel() {
    let Some((_tmp, dirs)) = long_details(false) else {
        return;
    };
    // A second core with as long a list.
    let info = dirs.cores.join("info");
    fs::copy(
        info.join("handmade_libretro.info"),
        info.join("gambatte_libretro.info"),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let (mut cores, texts) = details_of(&dirs, &ctx);
    assert!(sees(&texts, "bios00.bin"), "{texts:?}");
    assert!(!sees(&texts, LAST_BIOS), "{texts:?}");
    frame(&ctx, &mut cores, wheel(-100_000.0));
    let texts = settled(&ctx, &mut cores);
    assert!(sees(&texts, LAST_BIOS), "{texts:?}");
    assert_header(&texts);
    // The details of another core start at the top.
    cores.detail_firmware = cores.firmware_for(&id("gambatte"));
    cores.detail = Some(id("gambatte"));
    let texts = settled(&ctx, &mut cores);
    assert!(sees(&texts, "bios00.bin"), "{texts:?}");
}

#[test]
fn long_details_without_any_button_scroll_with_the_arrows() {
    let Some((_tmp, dirs)) = long_details(true) else {
        return;
    };
    for (down, up) in [
        (egui::Key::ArrowDown, egui::Key::ArrowUp),
        (egui::Key::PageDown, egui::Key::PageUp),
    ] {
        let ctx = egui::Context::default();
        let (mut cores, texts) = details_of(&dirs, &ctx);
        assert!(!sees(&texts, text::IMPORT_ONE.get(Lang::Fr)), "{texts:?}");
        assert!(!sees(&texts, LAST_BIOS), "{texts:?}");
        // From « Retour », the first focus of the screen, to « Fermer le détail ».
        frame(&ctx, &mut cores, vec![press(egui::Key::ArrowDown)]);
        for _ in 0..60 {
            frame(&ctx, &mut cores, vec![press(down)]);
        }
        let texts = settled(&ctx, &mut cores);
        assert!(sees(&texts, LAST_BIOS), "{down:?} {texts:?}");
        assert_header(&texts);
        for _ in 0..60 {
            frame(&ctx, &mut cores, vec![press(up)]);
        }
        let texts = settled(&ctx, &mut cores);
        assert!(sees(&texts, "bios00.bin"), "{up:?} {texts:?}");
    }
}

/// The widget that has the focus, if it is entirely on screen.
pub(super) fn focused_on_screen(ctx: &egui::Context) -> Option<egui::Id> {
    let id = ctx.memory(|m| m.focused())?;
    let r = ctx.read_response(id)?;
    (r.interact_rect.height() >= r.rect.height() - 1.0 && r.rect.bottom() <= 450.0).then_some(id)
}

#[test]
fn the_arrows_and_tab_bring_the_focused_button_on_screen() {
    let Some((_tmp, dirs)) = long_details(false) else {
        return;
    };
    for key in [egui::Key::ArrowDown, egui::Key::Tab] {
        let ctx = egui::Context::default();
        let (mut cores, _) = details_of(&dirs, &ctx);
        frame(&ctx, &mut cores, vec![press(egui::Key::ArrowDown)]);
        frame(&ctx, &mut cores, Vec::new());
        let close = ctx.memory(|m| m.focused()).unwrap();
        let mut seen = BTreeSet::new();
        // One button per BIOS: each takes the focus in turn, on screen.
        for _ in 0..40 {
            frame(&ctx, &mut cores, vec![press(key)]);
            settled(&ctx, &mut cores);
            let focused = focused_on_screen(&ctx).expect("focused button on screen");
            assert!(seen.insert(focused.value()), "{key:?}: {}", seen.len());
        }
        let texts = settled(&ctx, &mut cores);
        assert!(sees(&texts, LAST_BIOS), "{key:?} {texts:?}");
        if key == egui::Key::ArrowDown {
            for _ in 0..80 {
                frame(&ctx, &mut cores, vec![press(egui::Key::ArrowUp)]);
                frame(&ctx, &mut cores, Vec::new());
                if ctx.memory(|m| m.focused()) == Some(close) {
                    break;
                }
            }
            assert_eq!(ctx.memory(|m| m.focused()), Some(close));
        }
    }
}

#[test]
fn the_import_dialog_keeps_its_keys_and_wheel() {
    let Some((_tmp, dirs)) = long_details(true) else {
        return;
    };
    let ctx = egui::Context::default();
    let (mut cores, _) = details_of(&dirs, &ctx);
    frame(&ctx, &mut cores, vec![press(egui::Key::ArrowDown)]);
    cores.import.force_builtin_browser(dirs.system.clone());
    cores.import.start(None);
    assert!(cores.import.is_active());
    for _ in 0..20 {
        frame(&ctx, &mut cores, vec![press(egui::Key::PageDown)]);
    }
    let texts = settled(&ctx, &mut cores);
    assert!(sees(&texts, "bios00.bin"), "{texts:?}");
}

/// Focus on the button of the first BIOS, « Importer » pressed, `files` added while the dialog is open, then Esc.
fn import_then_close(dirs: &DataDirs, files: &[String]) -> (egui::Context, CoresUi) {
    let ctx = egui::Context::default();
    let (mut cores, _) = details_of(dirs, &ctx);
    cores.import.force_builtin_browser(dirs.system.clone());
    for _ in 0..2 {
        frame(&ctx, &mut cores, vec![press(egui::Key::ArrowDown)]);
        settled(&ctx, &mut cores);
    }
    frame(&ctx, &mut cores, vec![press(egui::Key::Enter)]);
    settled(&ctx, &mut cores);
    assert!(cores.import.is_active());
    for file in files {
        fs::write(dirs.system.join(file), b"x").unwrap();
    }
    // What the dialog does once it has installed something.
    if !files.is_empty() {
        cores.mark_dirty();
    }
    frame(&ctx, &mut cores, vec![press(egui::Key::Escape)]);
    settled(&ctx, &mut cores);
    assert!(!cores.import.is_active());
    assert!(cores.detail.is_some());
    (ctx, cores)
}

/// The focused button opens the import of `file`.
fn assert_imports(ctx: &egui::Context, cores: &mut CoresUi, file: &str) {
    assert!(focused_on_screen(ctx).is_some(), "no focus");
    frame(ctx, cores, vec![press(egui::Key::Enter)]);
    let texts = settled(ctx, cores);
    assert!(
        sees(&texts, &text::import_wanted(Lang::Fr, file)),
        "{texts:?}"
    );
}

#[test]
fn a_cancelled_import_gives_the_focus_back_to_its_button() {
    let Some((_tmp, dirs)) = long_details(false) else {
        return;
    };
    let (ctx, mut cores) = import_then_close(&dirs, &[]);
    assert_imports(&ctx, &mut cores, "bios00.bin");
}

#[test]
fn an_imported_bios_leaves_the_focus_to_the_next_button() {
    let Some((_tmp, dirs)) = long_details(false) else {
        return;
    };
    let (ctx, mut cores) = import_then_close(&dirs, &["bios00.bin".to_owned()]);
    let texts = settled(&ctx, &mut cores);
    assert!(
        sees(&texts, "bios00.bin"),
        "the page did not jump: {texts:?}"
    );
    assert_imports(&ctx, &mut cores, "bios01.bin");
}

#[test]
fn with_no_button_left_after_an_import_the_arrows_still_scroll() {
    let Some((_tmp, dirs)) = long_details(false) else {
        return;
    };
    let all: Vec<String> = (0..40).map(|i| format!("bios{i:02}.bin")).collect();
    let (ctx, mut cores) = import_then_close(&dirs, &all);
    assert!(focused_on_screen(&ctx).is_some(), "no focus");
    for _ in 0..60 {
        frame(&ctx, &mut cores, vec![press(egui::Key::ArrowDown)]);
    }
    let texts = settled(&ctx, &mut cores);
    assert!(sees(&texts, LAST_BIOS), "{texts:?}");
}
