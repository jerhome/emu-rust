//! Export and import of an added machine (design 8.4 §7), by the buttons of the settings, on data folders of their own.
//! Each test publishes its own catalog: one at a time.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use emu_runtime::JoypadButton;
use emu_ui::assets::cores::{CoreId, Platform};
use emu_ui::library_db::{Catalog, CustomSystemDraft, DatSource, DefinitionOrigin, write_custom};
use emu_ui::test_support::{DialogKind, LibraryHarness};
use emu_ui::{Config, DataDirs, KeyMap};
use winit::keyboard::KeyCode;

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A data folder, and beside it a folder where files are exported.
struct Root {
    _tmp: tempfile::TempDir,
    dirs: DataDirs,
    outside: PathBuf,
}

fn root() -> Root {
    let tmp = tempfile::tempdir().unwrap();
    // `/var` is a link on macOS: the data folder is compared with canonical paths.
    let base = tmp.path().canonicalize().unwrap();
    let dirs = DataDirs::under(&base.join("data"));
    dirs.create_all().unwrap();
    let outside = base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    Root {
        _tmp: tmp,
        dirs,
        outside,
    }
}

const FIC: &str = "Zz - Fictional";
const FILE: &str = "zzfic.emu-rust.toml";
const HERE: &str = "Exporter dans ce dossier";

fn draft(id: &str, database: &str, extensions: &[&str], cores: &[&str]) -> CustomSystemDraft {
    CustomSystemDraft {
        id: id.into(),
        name: format!("System {id}"),
        database: Some(database.to_owned()),
        extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
        dats: Vec::<DatSource>::new(),
        screenscraper: None,
        igdb: None,
        cores: cores.iter().map(|c| (*c).to_owned()).collect(),
        ignored_firmware: Vec::new(),
        computer: false,
        origin: DefinitionOrigin {
            core: cores[0].into(),
            info_name: None,
            created_by: "8.4.0".into(),
            created_unix: 1_764_028_800,
        },
    }
}

fn fic() -> CustomSystemDraft {
    draft("zzfic", FIC, &["fic"], &["fic_core"])
}

fn add(root: &Root, draft: &CustomSystemDraft) {
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    write_custom(&root.dirs.custom_systems, draft, &catalog).unwrap();
}

fn table(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// The library on the settings of the custom systems, `config` being the one on the disk.
fn harness(root: &Root, config: Config) -> LibraryHarness {
    config.save(&root.dirs.config_file).unwrap();
    opened(root, config)
}

fn opened(root: &Root, config: Config) -> LibraryHarness {
    emu_ui::publish_catalog(&root.dirs);
    let mut h = LibraryHarness::open(root.dirs.clone(), config);
    h.browse_from(&root.outside);
    h.open_custom_settings();
    h
}

/// Every file (with its bytes) and folder under `dir`.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![dir.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.insert(path.clone(), None);
                folders.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                found.insert(path, Some(bytes));
            }
        }
    }
    found
}

fn drawn(h: &LibraryHarness) -> String {
    h.drawn().join("\n")
}

// ---- export ----------------------------------------------------------------------------------------------

#[test]
fn an_export_writes_one_file_in_the_folder_chosen_and_names_what_it_leaves_out() {
    let _guard = lock();
    let root = root();
    add(&root, &fic());
    let mut config = Config::default();
    config.core_options.insert(
        "fic_core".into(),
        table(&[("fic_color", "on"), ("fic_dir", "/home/me/secret")]),
    );
    let mut h = harness(&root, config);
    let before = snapshot(&root.dirs.root);
    h.click("Exporter…");
    h.click(HERE);
    h.wait_text(FILE);
    let shown = drawn(&h);
    assert!(shown.contains("Machine exportée"), "{shown}");
    assert!(shown.contains("fic_dir"), "{shown}");
    assert!(!shown.contains("secret"), "{shown}");
    let text = std::fs::read_to_string(root.outside.join(FILE)).unwrap();
    assert!(text.contains("fic_color = \"on\""), "{text}");
    assert!(text.contains("database = \"Zz - Fictional\""), "{text}");
    assert!(
        !text.contains("fic_dir") && !text.contains("secret"),
        "{text}"
    );
    assert_eq!(snapshot(&root.outside).len(), 1, "no temporary file left");
    assert_eq!(snapshot(&root.dirs.root), before);
    h.click("OK");
    assert_eq!(h.dialog(), DialogKind::None);
}

#[test]
fn an_export_never_replaces_a_file() {
    let _guard = lock();
    let root = root();
    add(&root, &fic());
    std::fs::write(root.outside.join(FILE), "mine").unwrap();
    std::fs::write(root.outside.join("zzfic (2).emu-rust.toml"), "mine too").unwrap();
    let mut h = harness(&root, Config::default());
    h.click("Exporter…");
    h.click(HERE);
    h.wait_text("zzfic (3).emu-rust.toml");
    let read = |name: &str| std::fs::read_to_string(root.outside.join(name)).unwrap();
    assert_eq!(read(FILE), "mine");
    assert_eq!(read("zzfic (2).emu-rust.toml"), "mine too");
    assert!(read("zzfic (3).emu-rust.toml").contains("emu-rust-machine"));
}

#[test]
fn an_export_given_up_or_refused_writes_nothing() {
    let _guard = lock();
    let root = root();
    add(&root, &fic());
    let mut h = harness(&root, Config::default());
    h.click("Exporter…");
    h.wait_text(HERE);
    h.key(egui::Key::Escape);
    assert_eq!(h.dialog(), DialogKind::None);
    assert!(snapshot(&root.outside).is_empty());

    // The folder goes away while it is being chosen.
    h.click("Exporter…");
    h.wait_text(HERE);
    std::fs::remove_dir(&root.outside).unwrap();
    h.click(HERE);
    h.wait_text("Export impossible");
    assert!(drawn(&h).contains("n'a pas pu être écrit dans ce dossier"));
    assert!(!root.outside.exists());
    std::fs::create_dir(&root.outside).unwrap();

    // Without the settings, the file would lack the keys and not say it.
    std::fs::write(&root.dirs.config_file, "not = [toml").unwrap();
    let mut h = opened(&root, Config::load_or_default(&root.dirs.config_file));
    h.click("Exporter…");
    h.wait_text("Export impossible");
    assert!(drawn(&h).contains("config.toml est invalide : les touches"));
    assert!(snapshot(&root.outside).is_empty());
}

#[test]
fn a_machine_that_cannot_be_exported_says_why_in_both_languages() {
    let _guard = lock();
    for (lang, button, said) in [
        (
            emu_ui::Lang::Fr,
            "Exporter…",
            "ne peut pas être exportée : trop d'entrées dans options.fic_core.",
        ),
        (
            emu_ui::Lang::En,
            "Export…",
            "cannot be exported: too many entries in options.fic_core.",
        ),
    ] {
        let root = root();
        add(&root, &fic());
        let mut config = Config::default();
        config.ui.language = Some(lang);
        let options = (0..513).map(|i| (format!("o{i}"), "1".to_owned()));
        config
            .core_options
            .insert("fic_core".into(), options.collect());
        let mut h = harness(&root, config);
        h.click(button);
        h.frame();
        assert!(drawn(&h).contains(said), "{said}\n{}", drawn(&h));
        assert!(snapshot(&root.outside).is_empty());
    }
}

// ---- import ----------------------------------------------------------------------------------------------

/// A core file put there by hand; `false` where emu-rust has no cores (nothing to test then).
fn install(root: &Root, core: &str) -> bool {
    let Some(platform) = Platform::current() else {
        return false;
    };
    let name = platform.core_file_name(&CoreId::new(core).unwrap());
    std::fs::write(root.dirs.cores.join(name), b"x").unwrap();
    true
}

/// What the user set for the machine `zzfic` on the first computer.
fn config_of_fic() -> Config {
    let mut config = Config::default();
    let keys = KeyMap::new(vec![(KeyCode::KeyX, 0, JoypadButton::A)]);
    config.input.keyboard.insert("fic_core@zzfic".into(), keys);
    config
        .input
        .gamepad
        .bindings
        .insert("fic_core@zzfic".into(), table(&[("south", "b")]));
    config
        .core_options
        .insert("fic_core".into(), table(&[("fic_color", "on")]));
    config
}

/// The file another computer exports for `draft` with `config`.
fn exported(draft: &CustomSystemDraft, config: Config) -> String {
    let source = root();
    add(&source, draft);
    let mut h = harness(&source, config);
    h.click("Exporter…");
    h.click(HERE);
    h.wait_text("Machine exportée");
    std::fs::read_to_string(source.outside.join(format!("{}.emu-rust.toml", draft.id))).unwrap()
}

fn offer(root: &Root, name: &str, text: &str) {
    std::fs::write(root.outside.join(name), text).unwrap();
}

fn import(h: &mut LibraryHarness, name: &str) {
    h.click("Importer…");
    h.click(name);
}

fn saved(root: &Root) -> Config {
    Config::load(&root.dirs.config_file).unwrap()
}

fn definition(root: &Root, id: &str) -> PathBuf {
    root.dirs.custom_systems.join(format!("{id}.toml"))
}

const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Frames until the library lists `expected`.
fn wait_games(h: &mut LibraryHarness, expected: &[&str]) {
    let deadline = std::time::Instant::now() + WAIT;
    while h.games() != expected {
        assert!(std::time::Instant::now() < deadline, "{:?}", h.games());
        h.frame();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn a_machine_goes_to_another_computer_with_its_keys_and_options_and_its_games_are_found() {
    let _guard = lock();
    let mut mine = fic();
    mine.dats = vec![DatSource::NoIntro];
    mine.screenscraper = Some(12);
    let text = exported(&mine, config_of_fic());

    let root = root();
    if !install(&root, "fic_core") {
        return;
    }
    let games = root.dirs.root.join("roms").join("zzfic");
    std::fs::create_dir_all(&games).unwrap();
    std::fs::write(games.join("Fic Game.fic"), b"rom").unwrap();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.wait_text("Système ajouté");
    assert_eq!(h.dialog(), DialogKind::Added);
    wait_games(&mut h, &["Fic Game"]);

    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    assert_eq!(
        CustomSystemDraft::from_custom(&catalog, "zzfic"),
        Some(mine)
    );
    let (got, sent) = (saved(&root), config_of_fic());
    assert_eq!(got.input.keyboard, sent.input.keyboard);
    assert_eq!(got.input.gamepad.bindings, sent.input.gamepad.bindings);
    assert_eq!(got.core_options, sent.core_options);
    assert_eq!(h.config().core_options, sent.core_options, "used at once");
}

#[test]
fn the_folder_of_an_imported_cd_machine_is_made_and_its_redump_database_is_looked_for() {
    let _guard = lock();
    let text = exported(
        &draft(
            "pcenginecd",
            "NEC - PC Engine CD - TurboGrafx-CD",
            &["cue", "chd"],
            &["fic_core"],
        ),
        Config::default(),
    );
    let root = root();
    if !install(&root, "fic_core") {
        return;
    }
    offer(&root, "machine.toml", &text);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = rt.block_on(wiremock::MockServer::start());
    let mut h = harness(&root, Config::default());
    h.set_dat_source(&format!("{}/", server.uri()));
    import(&mut h, "machine.toml");
    h.wait_text("Système ajouté");
    h.wait_dat_work(WAIT);
    let asked: Vec<String> = rt
        .block_on(server.received_requests())
        .unwrap()
        .iter()
        .map(|r| r.url.path().to_owned())
        .collect();
    assert_eq!(
        asked,
        ["/metadat/redump/NEC%20-%20PC%20Engine%20CD%20-%20TurboGrafx-CD.dat"]
    );
    assert!(root.dirs.root.join("roms").join("pcenginecd").is_dir());
}

/// Imports `text` and reads why it is refused; the data folder does not change by a byte.
#[track_caller]
fn refused(root: &Root, h: &mut LibraryHarness, text: &str, why: &str) {
    offer(root, "refused.toml", text);
    let before = snapshot(&root.dirs.root);
    import(h, "refused.toml");
    h.wait_text("Import impossible");
    let shown = drawn(h);
    assert!(shown.contains(why), "{why}\n{shown}");
    h.click("OK");
    assert_eq!(h.dialog(), DialogKind::None);
    assert_eq!(snapshot(&root.dirs.root), before);
}

#[test]
fn a_machine_emu_rust_supports_or_that_doubles_another_one_is_refused() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    let root = root();
    add(
        &root,
        &draft("zzother", "Zz - Other", &["oth"], &["fic_core"]),
    );
    let mut h = harness(&root, Config::default());
    let with = |from: &str, to: &str| text.replace(from, to);
    let snes = "Nintendo - Super Nintendo Entertainment System";
    refused(
        &root,
        &mut h,
        &with("id = \"zzfic\"", "id = \"snes\""),
        "emu-rust prend déjà en charge cette machine : Super Nintendo",
    );
    refused(
        &root,
        &mut h,
        &with(FIC, snes),
        "emu-rust prend déjà en charge cette machine : Super Nintendo",
    );
    refused(
        &root,
        &mut h,
        &with(FIC, "Zz - Other"),
        "double emploi avec une machine déjà ajoutée : System zzother",
    );
}

#[test]
fn a_damaged_or_foreign_file_is_refused_and_says_why() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    let root = root();
    let mut h = harness(&root, Config::default());
    for (bad, why) in [
        (
            "[ui]\nlanguage = \"fr\"\n".to_owned(),
            "n'est pas une machine exportée",
        ),
        (text.replace("KeyX", "KeyNope"), "KeyNope"),
        (text.replace("[definition", "[[definition"), "abîmé"),
        (
            text.replacen("format = 1", "format = 9", 1),
            "version plus récente",
        ),
        (text.replace("\"fic\"", "\"zip\""), "définition"),
        (format!("{text}#{}", "x".repeat(256 * 1024)), "trop gros"),
    ] {
        refused(&root, &mut h, &bad, why);
    }
    // A definition the user wrote with an error is not written over.
    std::fs::create_dir_all(&root.dirs.custom_systems).unwrap();
    std::fs::write(definition(&root, "zzfic"), "format = 1\nmine").unwrap();
    refused(&root, &mut h, &text, "zzfic.toml");
}

/// What emu-ui itself refuses is said in the language of the user; only what `toml` and emu-library say stays in English.
#[test]
fn every_refused_value_is_named_in_both_languages() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    let with = |from: &str, to: &str| {
        assert!(text.contains(from), "{from}\n{text}");
        text.replacen(from, to, 1).into_bytes()
    };
    let pad = "[gamepad.fic_core]";
    let twice = format!("[[keyboard.fic_core]]\nkey = 'KeyX'\nport = 1\nbutton = 'b'\n{pad}");
    let buttons: String = (0..33).map(|i| format!("b{i} = 'b'\n")).collect();
    let mut not_text = text.clone().into_bytes();
    not_text.extend(b"# \xff");
    let cases = [
        (
            with("KeyX", "KeyNope"),
            "touche inconnue : KeyNope",
            "unknown key: KeyNope",
        ),
        (
            with("KeyX", "ControlLeft"),
            "touche réservée aux raccourcis : ControlLeft",
            "key reserved for shortcuts: ControlLeft",
        ),
        (
            with(pad, &twice),
            "touche utilisée deux fois : KeyX",
            "key bound twice: KeyX",
        ),
        (
            with("port = 0", "port = 9"),
            "port inconnu : 9",
            "unknown port: 9",
        ),
        (
            with("button = \"a\"", "button = 'turbo'"),
            "bouton inconnu : turbo",
            "unknown button: turbo",
        ),
        (
            with("south = \"b\"", &buttons),
            "trop d'entrées dans gamepad.fic_core",
            "too many entries in gamepad.fic_core",
        ),
        (
            with("fic_color", "'fic color'"),
            "option refusée : fic color",
            "option not allowed: fic color",
        ),
        (
            with("[options.fic_core]", "[options.gone]"),
            "core absent de cette machine : gone",
            "not a core of this machine: gone",
        ),
        (
            with("format = 1\n", ""),
            "numéro de format absent ou refusé",
            "format number missing or not allowed",
        ),
        (
            not_text,
            "le texte n'est pas en UTF-8",
            "the text is not UTF-8",
        ),
        (
            with("[definition", "[[definition"),
            "syntaxe refusée : ",
            "invalid syntax: ",
        ),
        (
            with("id = \"zzfic\"", "id = '../zzfic'"),
            "définition refusée : ",
            "invalid definition: ",
        ),
    ];
    for (lang, button, title) in [
        (emu_ui::Lang::Fr, "Importer…", "Import impossible"),
        (emu_ui::Lang::En, "Import…", "Cannot import"),
    ] {
        let root = root();
        let mut config = Config::default();
        config.ui.language = Some(lang);
        let mut h = harness(&root, config);
        for (bad, fr, en) in &cases {
            std::fs::write(root.outside.join("refused.toml"), bad).unwrap();
            h.click(button);
            h.click("refused.toml");
            h.wait_text(title);
            let shown = drawn(&h);
            let said = if lang == emu_ui::Lang::Fr { fr } else { en };
            assert!(shown.contains(said), "{said}\n{shown}");
            h.click("OK");
        }
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_not_an_ordinary_file() {
    let _guard = lock();
    let text = exported(&fic(), Config::default());
    let root = root();
    std::fs::write(root.dirs.root.join("real.txt"), text).unwrap();
    std::os::unix::fs::symlink(
        root.dirs.root.join("real.txt"),
        root.outside.join("link.toml"),
    )
    .unwrap();
    let mut h = harness(&root, Config::default());
    import(&mut h, "link.toml");
    h.wait_text("Import impossible");
    assert!(drawn(&h).contains("fichier ordinaire"));
}

#[test]
fn an_import_is_refused_while_config_toml_is_locked() {
    let _guard = lock();
    let root = root();
    std::fs::write(&root.dirs.config_file, "not = [toml").unwrap();
    let mut h = opened(&root, Config::load_or_default(&root.dirs.config_file));
    let before = snapshot(&root.dirs.root);
    h.click("Importer…");
    h.wait_text("Import impossible");
    assert!(drawn(&h).contains("config.toml est invalide : les touches"));
    assert_eq!(snapshot(&root.dirs.root), before);
}

// ---- the questions ---------------------------------------------------------------------------------------

#[test]
fn a_machine_already_there_is_replaced_only_when_the_user_says_so() {
    let _guard = lock();
    let mut theirs = fic();
    theirs.name = "Their Name".into();
    theirs.extensions = vec!["fic".into(), "fi2".into()];
    let text = exported(&theirs, Config::default());

    let root = root();
    if !install(&root, "fic_core") {
        return;
    }
    add(&root, &fic());
    let game = root
        .dirs
        .root
        .join("roms")
        .join("zzfic")
        .join("Fic Game.fic");
    std::fs::create_dir_all(game.parent().unwrap()).unwrap();
    std::fs::write(&game, b"rom").unwrap();
    let save = root.dirs.root.join("saves").join("Fic Game.srm");
    std::fs::create_dir_all(save.parent().unwrap()).unwrap();
    std::fs::write(&save, b"progress").unwrap();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    let before = snapshot(&root.dirs.root);

    // The safe answer has the keyboard: Enter keeps the machine, Escape too.
    for key in [egui::Key::Enter, egui::Key::Escape] {
        import(&mut h, FILE);
        h.wait_text("Remplacer");
        assert!(drawn(&h).contains("System zzfic"), "{}", drawn(&h));
        assert_eq!(h.focused().as_deref(), Some("Annuler"));
        h.key(key);
        assert_eq!(h.dialog(), DialogKind::None);
        assert_eq!(snapshot(&root.dirs.root), before);
    }

    import(&mut h, FILE);
    h.click("Remplacer");
    h.wait_text("Système ajouté");
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    assert_eq!(
        CustomSystemDraft::from_custom(&catalog, "zzfic"),
        Some(theirs)
    );
    assert_eq!(std::fs::read(&game).unwrap(), b"rom");
    assert_eq!(std::fs::read(&save).unwrap(), b"progress");
}

/// Settings of the user that differ from [`config_of_fic`].
fn other_config() -> Config {
    let mut config = Config::default();
    let keys = KeyMap::new(vec![(KeyCode::KeyQ, 0, JoypadButton::A)]);
    config.input.keyboard.insert("fic_core@zzfic".into(), keys);
    config
        .core_options
        .insert("fic_core".into(), table(&[("fic_color", "off")]));
    config
}

#[test]
fn keys_and_options_already_set_are_kept_or_replaced_as_the_user_answers() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    for (answer, theirs) in [
        ("Garder les miens", false),
        ("Prendre ceux du fichier", true),
    ] {
        let root = root();
        if !install(&root, "fic_core") {
            return;
        }
        offer(&root, FILE, &text);
        let mut h = harness(&root, other_config());
        let before = snapshot(&root.dirs.root);
        for key in ["Escape", "Annuler"] {
            import(&mut h, FILE);
            h.wait_text("Garder les miens");
            assert_eq!(h.focused().as_deref(), Some("Garder les miens"));
            match key {
                "Escape" => drop(h.key(egui::Key::Escape)),
                label => h.click(label),
            }
            assert_eq!(h.dialog(), DialogKind::None);
            assert_eq!(snapshot(&root.dirs.root), before, "{key}");
        }
        import(&mut h, FILE);
        h.click(answer);
        h.wait_text("Système ajouté");
        let got = saved(&root);
        let wanted = if theirs {
            config_of_fic()
        } else {
            other_config()
        };
        assert_eq!(got.input.keyboard, wanted.input.keyboard, "{answer}");
        assert_eq!(got.core_options, wanted.core_options, "{answer}");
        // Never set here: taken from the file whatever the answer.
        assert_eq!(
            got.input.gamepad.bindings,
            config_of_fic().input.gamepad.bindings
        );
    }
}

#[test]
fn the_same_keys_and_options_ask_nothing() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    let root = root();
    if !install(&root, "fic_core") {
        return;
    }
    offer(&root, FILE, &text);
    let mut h = harness(&root, config_of_fic());
    import(&mut h, FILE);
    h.wait_text("Système ajouté");
}

#[test]
fn the_options_of_the_amiga_change_only_if_the_user_takes_those_of_the_file() {
    let _guard = lock();
    let machine = draft("zzfic", FIC, &["fic"], &["puae"]);
    let mut theirs = Config::default();
    theirs
        .core_options
        .insert("puae".into(), table(&[("puae_model", "A1200")]));
    let text = exported(&machine, theirs.clone());
    for (answer, options) in [
        ("Garder les miens", Config::default().core_options),
        ("Prendre ceux du fichier", theirs.core_options),
    ] {
        let root = root();
        if !install(&root, "puae") {
            return;
        }
        // Another added machine uses the core too.
        add(&root, &draft("zzother", "Zz - Other", &["oth"], &["puae"]));
        offer(&root, FILE, &text);
        // The options of the Amiga were never changed here.
        let mut h = harness(&root, Config::default());
        import(&mut h, FILE);
        h.wait_text("Garder les miens");
        let shown = drawn(&h);
        assert!(shown.contains("Amiga, System zzother"), "{shown}");
        h.click(answer);
        h.wait_text("Système ajouté");
        assert_eq!(saved(&root).core_options, options, "{answer}");
        assert_eq!(h.config().core_options, options, "{answer}");
    }
}

#[test]
fn settings_that_cannot_be_saved_leave_the_machines_as_they_were() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    for there in [false, true] {
        let root = root();
        if !install(&root, "fic_core") {
            return;
        }
        if there {
            let mut mine = fic();
            mine.name = "Mine".into();
            add(&root, &mine);
        }
        offer(&root, FILE, &text);
        // A folder in the place of the file cannot be written over.
        let mut h = opened(&root, Config::default());
        let _ = std::fs::remove_file(&root.dirs.config_file);
        std::fs::create_dir(&root.dirs.config_file).unwrap();
        let before = snapshot(&root.dirs.root);
        import(&mut h, FILE);
        if there {
            h.click("Remplacer");
        }
        h.wait_text("Import impossible");
        assert!(drawn(&h).contains("Réglages non enregistrés"));
        assert_eq!(snapshot(&root.dirs.root), before, "already there: {there}");
        assert!(h.config().core_options.is_empty());
        assert!(!h.publication_waits());
    }
}

/// A server that has these cores (none is ever loaded), `gated`: they do not come before `release`.
struct Buildbot {
    rt: tokio::runtime::Runtime,
    server: wiremock::MockServer,
    gate: Option<Gate>,
}

/// Stands before the server and keeps back what asks for a core: an installation lasts as long as a test needs it.
struct Gate {
    url: String,
    state: Arc<(Mutex<GateState>, Condvar)>,
}

#[derive(Default)]
struct GateState {
    held: bool,
    open: bool,
}

fn gate(upstream: SocketAddr) -> Gate {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new((Mutex::new(GateState::default()), Condvar::new()));
    let shared = Arc::clone(&state);
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let mut client = client.unwrap();
            let mut server = TcpStream::connect(upstream).unwrap();
            let mut back = (server.try_clone().unwrap(), client.try_clone().unwrap());
            std::thread::spawn(move || std::io::copy(&mut back.0, &mut back.1));
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || {
                let mut request = [0; 8192];
                while let Ok(n @ 1..) = client.read(&mut request) {
                    if request[..n].windows(10).any(|w| w == b"_libretro.") {
                        let (lock, released) = &*shared;
                        let mut state = lock.lock().unwrap();
                        state.held = true;
                        drop(released.wait_while(state, |s| !s.open).unwrap());
                    }
                    if server.write_all(&request[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    Gate { url, state }
}

fn zip_of(name: &str, data: &[u8]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer
        .start_file(name, zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(data).unwrap();
    writer.finish().unwrap().into_inner()
}

/// `None` where emu-rust has no cores.
fn buildbot(cores: &[&str], answer: u16, gated: bool) -> Option<Buildbot> {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    let platform = Platform::current()?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = rt.block_on(wiremock::MockServer::start());
    let serve = |at: String, response: ResponseTemplate| {
        let mock = Mock::given(method("GET")).and(path(at));
        rt.block_on(mock.respond_with(response).mount(&server));
    };
    let latest = format!("/nightly/{}/latest", platform.buildbot_dir());
    // A core of another machine is always there: a list without any core is an error.
    let mut index = "2026-11-20 00000000 unrelated_libretro.so.zip\n"
        .replace("so", platform.library_extension());
    for core in cores {
        let name = platform.core_file_name(&CoreId::new(core).unwrap());
        let crc = crc32fast::hash(core.as_bytes());
        index += &format!("2026-11-20 {crc:08x} {name}.zip\n");
        let zip = ResponseTemplate::new(answer).set_body_bytes(zip_of(&name, core.as_bytes()));
        serve(format!("{latest}/{name}.zip"), zip);
    }
    serve(
        format!("{latest}/.index-extended"),
        ResponseTemplate::new(200).set_body_string(index),
    );
    let info = zip_of("unrelated_libretro.info", b"display_name = \"Unrelated\"\n");
    serve(
        "/assets/frontend/info.zip".into(),
        ResponseTemplate::new(200).set_body_bytes(info),
    );
    let gate = gated.then(|| gate(*server.address()));
    Some(Buildbot { rt, server, gate })
}

impl Buildbot {
    fn url(&self) -> String {
        match &self.gate {
            Some(gate) => gate.url.clone(),
            None => self.server.uri(),
        }
    }

    /// Frames until the request of a core is kept back.
    fn wait_held(&self, h: &mut LibraryHarness) {
        let (lock, _) = &*self.gate.as_ref().unwrap().state;
        let deadline = std::time::Instant::now() + WAIT;
        while !lock.lock().unwrap().held {
            assert!(std::time::Instant::now() < deadline, "never asked");
            h.frame();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn release(&self) {
        let (lock, released) = &*self.gate.as_ref().unwrap().state;
        lock.lock().unwrap().open = true;
        released.notify_all();
    }

    /// Files of cores asked for.
    fn cores_asked(&self) -> Vec<String> {
        let requests = self.rt.block_on(self.server.received_requests()).unwrap();
        requests
            .iter()
            .filter_map(|r| r.url.path().rsplit('/').next())
            .filter_map(|name| name.split_once("_libretro."))
            .map(|(core, _)| core.to_owned())
            .collect()
    }
}

fn core_file(root: &Root, core: &str) -> PathBuf {
    let platform = Platform::current().unwrap();
    root.dirs
        .cores
        .join(platform.core_file_name(&CoreId::new(core).unwrap()))
}

/// Everything but the cores: an installation given up may leave its list of cores.
fn without_cores(root: &Root) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = snapshot(&root.dirs.root);
    found.retain(|path, _| !path.starts_with(root.dirs.cores.parent().unwrap()));
    found
}

#[test]
fn a_missing_core_is_asked_about_and_nothing_is_written_when_the_user_gives_up() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    let root = root();
    offer(&root, FILE, &text);
    // Accepted before: asked again all the same.
    let mut config = Config::default();
    config
        .custom_systems
        .content_accepted
        .insert("fic_core".into());
    let mut h = harness(&root, config);
    let before = snapshot(&root.dirs.root);
    for key in [egui::Key::Enter, egui::Key::Escape] {
        import(&mut h, FILE);
        h.wait_text("Installer et importer");
        let shown = drawn(&h);
        assert!(shown.contains("n'a pas examiné"), "{shown}");
        assert!(shown.contains("fic_core"), "{shown}");
        assert_eq!(h.focused().as_deref(), Some("Annuler"));
        h.key(key);
        assert_eq!(h.dialog(), DialogKind::None);
        assert_eq!(snapshot(&root.dirs.root), before);
    }
}

#[test]
fn a_machine_can_be_imported_without_its_core_and_with_the_keyboard_alone() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    let root = root();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.wait_text("Importer sans installer");
    for label in [
        "Annuler",
        "Installer et importer",
        "Importer sans installer",
    ] {
        assert_eq!(h.focused().as_deref(), Some(label));
        if label != "Importer sans installer" {
            h.key(egui::Key::Tab);
        }
    }
    h.key(egui::Key::Enter);
    h.wait_text("Système ajouté");
    assert!(definition(&root, "zzfic").is_file());
    let got = saved(&root);
    assert_eq!(got.core_options, config_of_fic().core_options);
    // The agreement is for the first launch.
    assert!(got.custom_systems.content_accepted.is_empty());
}

#[test]
fn the_first_core_that_exists_for_this_system_is_installed_and_no_other() {
    let _guard = lock();
    let machine = draft("zzfic", FIC, &["fic"], &["zz_absent", "zz_two", "zz_three"]);
    let text = exported(&machine, Config::default());
    let Some(bot) = buildbot(&["zz_two", "zz_three"], 200, false) else {
        return;
    };
    let root = root();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    h.set_buildbot(&bot.url());
    import(&mut h, FILE);
    h.click("Installer et importer");
    h.wait_text("Système ajouté");
    assert_eq!(bot.cores_asked(), ["zz_two"]);
    assert_eq!(
        std::fs::read(core_file(&root, "zz_two")).unwrap(),
        b"zz_two"
    );
    assert!(definition(&root, "zzfic").is_file());
    let accepted = saved(&root).custom_systems.content_accepted;
    assert_eq!(accepted.into_iter().collect::<Vec<_>>(), ["zz_two"]);
}

#[test]
fn one_core_already_installed_is_enough() {
    let _guard = lock();
    let machine = draft("zzfic", FIC, &["fic"], &["zz_absent", "zz_two"]);
    let text = exported(&machine, Config::default());
    let root = root();
    if !install(&root, "zz_two") {
        return;
    }
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.wait_text("Système ajouté");
}

#[test]
fn no_core_for_this_system_is_said_and_the_machine_can_still_be_imported() {
    let _guard = lock();
    let text = exported(&fic(), Config::default());
    let Some(bot) = buildbot(&[], 200, false) else {
        return;
    };
    let root = root();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    h.set_buildbot(&bot.url());
    let before = without_cores(&root);
    import(&mut h, FILE);
    h.click("Installer et importer");
    h.wait_text("Aucun core de cette machine n'existe pour ce système");
    assert_eq!(without_cores(&root), before);
    h.click("Importer sans installer");
    h.wait_text("Système ajouté");
    assert!(definition(&root, "zzfic").is_file());
}

#[test]
fn an_installation_that_fails_or_is_given_up_imports_nothing() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    for slow in [false, true] {
        let answer = if slow { 200 } else { 404 };
        let Some(bot) = buildbot(&["fic_core"], answer, slow) else {
            return;
        };
        let root = root();
        offer(&root, FILE, &text);
        let mut h = harness(&root, Config::default());
        h.set_buildbot(&bot.url());
        let before = without_cores(&root);
        import(&mut h, FILE);
        h.click("Installer et importer");
        if slow {
            h.wait_text("Installation du core");
            bot.wait_held(&mut h);
            h.key(egui::Key::Escape);
            assert!(h.install_ending());
            bot.release();
        } else {
            h.wait_text("Le core n'a pas été installé");
            h.click("Annuler");
        }
        assert_eq!(h.dialog(), DialogKind::None);
        let deadline = std::time::Instant::now() + WAIT;
        while h.install_ending() {
            assert!(std::time::Instant::now() < deadline, "never over");
            h.frame();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(without_cores(&root), before);
        assert!(!core_file(&root, "fic_core").exists());
        assert!(h.config().core_options.is_empty());
    }
}

#[test]
fn a_core_emu_rust_has_examined_asks_for_no_agreement() {
    let _guard = lock();
    let machine = draft("zzfic", FIC, &["fic"], &["puae"]);
    let text = exported(&machine, Config::default());
    let Some(bot) = buildbot(&["puae"], 200, false) else {
        return;
    };
    let root = root();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    h.set_buildbot(&bot.url());
    import(&mut h, FILE);
    h.wait_text("Installer et importer");
    assert!(!drawn(&h).contains("examiné"), "{}", drawn(&h));
    h.click("Installer et importer");
    h.wait_text("Système ajouté");
    assert!(saved(&root).custom_systems.content_accepted.is_empty());
}

#[test]
fn every_question_is_asked_in_english_too() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    let root = root();
    add(&root, &fic());
    offer(&root, FILE, &text);
    let mut config = other_config();
    config.ui.language = Some(emu_ui::Lang::En);
    let mut h = harness(&root, config);
    h.click("Import…");
    h.click(FILE);
    h.wait_text("is already there. Replace it with the one from the file?");
    h.click("Replace");
    h.wait_text("Keep mine");
    h.click("Use those of the file");
    h.wait_text("Install and import");
    assert!(drawn(&h).contains("has not examined"));
    h.click("Import without installing");
    h.wait_text("System added");
}

// ---- the refusals that depend on the moment --------------------------------------------------------------

#[test]
fn an_import_waits_for_the_list_of_machines_to_be_up_to_date() {
    let _guard = lock();
    let root = root();
    let mut h = harness(&root, Config::default());
    let hold = emu_ui::test_support::hold_catalog();
    h.add_systems(vec![draft(
        "zzother",
        "Zz - Other",
        &["oth"],
        &["fic_core"],
    )]);
    assert!(h.publication_waits());
    h.click("Importer…");
    h.wait_text("Import impossible");
    assert!(drawn(&h).contains("réessayez à la fin"));
    drop(hold);
}

#[test]
fn a_machine_that_comes_while_the_question_is_open_is_not_written_over() {
    let _guard = lock();
    let text = exported(&fic(), Config::default());
    let root = root();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.wait_text("Importer sans installer");
    let mut mine = fic();
    mine.name = "Mine".into();
    add(&root, &mine);
    let before = snapshot(&root.dirs.root);
    h.click("Importer sans installer");
    h.wait_text("Import impossible");
    assert!(drawn(&h).contains("entre-temps"));
    assert_eq!(snapshot(&root.dirs.root), before);
}

/// A switch of `mysnes` to the official `snes` that is not over (journal under `<data>/rangement`).
fn open_switch(root: &Root) {
    use emu_ui::library_db::{
        KeysChoice, Library, ScanOptions, SwitchChoices, SwitchMove, TidyOptions,
    };
    let snes = "Nintendo - Super Nintendo Entertainment System";
    add(root, &draft("mysnes", snes, &["sfc"], &["fic_core"]));
    emu_ui::publish_catalog(&root.dirs);
    let roms = root.dirs.root.join("roms");
    std::fs::create_dir_all(roms.join("mysnes")).unwrap();
    std::fs::write(roms.join("mysnes").join("Game.sfc"), [7; 3000]).unwrap();
    let never = std::sync::atomic::AtomicBool::new(false);
    let (mut db, _) = Library::open(&root.dirs.library_db).unwrap();
    let scan = ScanOptions {
        roots: vec![roms.clone()],
        ..ScanOptions::default()
    };
    db.scan(&scan, &never, &mut |_| {}).unwrap();
    let options = TidyOptions::new(&roms, &root.dirs.tidy_journals)
        .unwrap()
        .with_systems_dir(&root.dirs.custom_systems);
    let switch = SwitchMove {
        custom_id: "mysnes".into(),
        official_id: "snes".into(),
    };
    let official = Catalog::official();
    let plan = db
        .plan_switch(&options, &official, &switch, &never, &mut |_| {})
        .unwrap();
    let choices = SwitchChoices {
        keys: KeysChoice::KeepUser,
        prior_preference: None,
        prior_profile: None,
    };
    db.apply_switch(&options, &plan, &choices, &never, &mut |_| {})
        .unwrap();
}

#[test]
fn a_machine_whose_switch_is_not_over_is_refused() {
    let _guard = lock();
    let text = exported(
        &draft("mysnes", FIC, &["fic"], &["fic_core"]),
        Config::default(),
    );
    let root = root();
    open_switch(&root);
    offer(&root, "machine.toml", &text);
    let mut h = harness(&root, Config::default());
    let mine = std::fs::read(definition(&root, "mysnes")).unwrap();
    import(&mut h, "machine.toml");
    h.wait_text("Import impossible");
    let shown = drawn(&h);
    assert!(shown.contains("Une bascule de « mysnes »"), "{shown}");
    assert_eq!(std::fs::read(definition(&root, "mysnes")).unwrap(), mine);
}

// ---- a replaced machine loses nothing --------------------------------------------------------------------

#[test]
fn a_favorite_of_an_extension_the_file_does_not_have_stays_with_its_history() {
    use emu_ui::library_db::{Library, ScanOptions};
    let _guard = lock();
    let mut theirs = fic();
    theirs.extensions = vec!["fi2".into()];
    let text = exported(&theirs, Config::default());
    let root = root();
    if !install(&root, "fic_core") {
        return;
    }
    add(&root, &fic());
    emu_ui::publish_catalog(&root.dirs);
    let roms = root.dirs.root.join("roms");
    std::fs::create_dir_all(roms.join("zzfic")).unwrap();
    std::fs::write(roms.join("zzfic").join("Favorite.fic"), b"rom").unwrap();
    std::fs::write(roms.join("zzfic").join("New.fi2"), b"other").unwrap();
    {
        let (mut db, _) = Library::open(&root.dirs.library_db).unwrap();
        let scan = ScanOptions {
            roots: vec![roms],
            ..ScanOptions::default()
        };
        let never = std::sync::atomic::AtomicBool::new(false);
        db.scan(&scan, &never, &mut |_| {}).unwrap();
        let game = db.games().unwrap().remove(0);
        db.set_favorite(game.id, true).unwrap();
        db.record_played(game.id, 1_764_000_000).unwrap();
        db.record_played(game.id, 1_764_000_001).unwrap();
    }
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.wait_text("Remplacer");
    let shown = drawn(&h);
    assert!(
        shown.contains("Les formats de fichiers qu'elle accepte déjà sont gardés"),
        "{shown}"
    );
    h.click("Remplacer");
    h.wait_text("Système ajouté");
    // The scan that follows is over once it lists the game of the new format.
    wait_games(&mut h, &["Favorite", "New"]);
    let (db, _) = Library::open(&root.dirs.library_db).unwrap();
    let games = db.games().unwrap();
    let kept = games.iter().find(|g| g.title == "Favorite").unwrap();
    assert!(kept.favorite);
    assert_eq!(kept.play_count, 2);
    assert_eq!(kept.last_played_unix, Some(1_764_000_001));
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    let extensions = &catalog.system("zzfic").unwrap().extensions;
    assert_eq!(extensions, &["fi2", "fic"]);
}

#[test]
fn a_machine_with_cds_does_not_replace_one_with_cartridges_nor_the_reverse() {
    let _guard = lock();
    let cartridges = fic();
    let discs = draft("zzfic", FIC, &["cue", "chd"], &["fic_core"]);
    for (here, there) in [(&cartridges, &discs), (&discs, &cartridges)] {
        let text = exported(there, Config::default());
        let root = root();
        add(&root, here);
        let mut h = harness(&root, Config::default());
        refused(
            &root,
            &mut h,
            &text,
            "l'une a des CD, l'autre des cartouches",
        );
    }
}

#[test]
fn a_machine_that_would_have_too_many_extensions_is_refused() {
    let _guard = lock();
    // As many as a definition may have, on each side.
    let many =
        |prefix: char| -> Vec<String> { (0..64).map(|i| format!("{prefix}{i:02}")).collect() };
    let mut theirs = fic();
    theirs.extensions = many('t');
    let text = exported(&theirs, Config::default());
    let root = root();
    let mut mine = fic();
    mine.extensions = many('m');
    add(&root, &mine);
    let mut h = harness(&root, Config::default());
    refused(&root, &mut h, &text, "trop de formats");
}

// ---- after the first review ------------------------------------------------------------------------------

#[test]
fn a_deleted_machine_that_can_come_back_still_counts_among_those_of_a_core() {
    use emu_ui::library_db::{Retirement, retire_custom};
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    let root = root();
    if !install(&root, "fic_core") {
        return;
    }
    add(
        &root,
        &draft("zzgone", "Zz - Gone", &["gon"], &["fic_core"]),
    );
    let systems = &root.dirs.custom_systems;
    retire_custom(systems, "zzgone", Retirement::Removed, 1_764_000_000).unwrap();
    // A definition with an error (no extension left) counts too: the user may fix it.
    add(&root, &draft("zzbad", "Zz - Bad", &["bad"], &["fic_core"]));
    let bad = definition(&root, "zzbad");
    let broken = std::fs::read_to_string(&bad)
        .unwrap()
        .replace("[\"bad\"]", "[]");
    std::fs::write(&bad, broken).unwrap();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.wait_text("Garder les miens");
    let shown = drawn(&h);
    assert!(shown.contains("System zzbad, System zzgone"), "{shown}");
    h.click("Garder les miens");
    h.wait_text("Système ajouté");
    assert!(saved(&root).core_options.is_empty());
}

#[test]
fn what_is_left_out_says_what_it_is_and_of_which_core() {
    let _guard = lock();
    let machine = draft("zzfic", FIC, &["fic"], &["fic_core", "zz_two"]);
    for (lang, said) in [
        (
            emu_ui::Lang::Fr,
            "touche ControlLeft (fic_core), bouton bogus (fic_core), option fic_dir (fic_core), option fic_dir (zz_two)",
        ),
        (
            emu_ui::Lang::En,
            "key ControlLeft (fic_core), button bogus (fic_core), option fic_dir (fic_core), option fic_dir (zz_two)",
        ),
    ] {
        let root = root();
        add(&root, &machine);
        let mut config = Config::default();
        config.ui.language = Some(lang);
        // The same key for two players: named once.
        let keys = KeyMap::new(vec![
            (KeyCode::KeyX, 0, JoypadButton::A),
            (KeyCode::ControlLeft, 0, JoypadButton::B),
            (KeyCode::ControlLeft, 1, JoypadButton::B),
        ]);
        config.input.keyboard.insert("fic_core@zzfic".into(), keys);
        config
            .input
            .gamepad
            .bindings
            .insert("fic_core@zzfic".into(), table(&[("bogus", "b")]));
        for core in ["fic_core", "zz_two"] {
            config
                .core_options
                .insert(core.into(), table(&[("fic_dir", "/home/me")]));
        }
        let mut h = harness(&root, config);
        let (export, here) = match lang {
            emu_ui::Lang::En => ("Export…", "Export to this folder"),
            _ => ("Exporter…", HERE),
        };
        h.click(export);
        h.click(here);
        h.wait_text(FILE);
        assert!(drawn(&h).contains(said), "{}", drawn(&h));
    }
}

#[test]
fn an_installation_given_up_is_followed_to_its_end() {
    let _guard = lock();
    let text = exported(&fic(), Config::default());
    let Some(bot) = buildbot(&["fic_core"], 200, true) else {
        return;
    };
    let root = root();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    h.set_buildbot(&bot.url());
    import(&mut h, FILE);
    h.click("Installer et importer");
    // Given up once the server holds the core: the task cannot stop before its answer.
    bot.wait_held(&mut h);
    h.key(egui::Key::Escape);
    assert_eq!(h.dialog(), DialogKind::None);
    assert!(h.install_ending());
    bot.release();
    let deadline = std::time::Instant::now() + WAIT;
    while h.install_ending() {
        assert!(std::time::Instant::now() < deadline, "never over");
        h.frame();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!definition(&root, "zzfic").exists());
}

#[test]
fn a_setting_changed_during_the_installation_is_kept() {
    let _guard = lock();
    let text = exported(&fic(), config_of_fic());
    let Some(bot) = buildbot(&["fic_core"], 200, true) else {
        return;
    };
    let root = root();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    h.set_buildbot(&bot.url());
    import(&mut h, FILE);
    h.click("Installer et importer");
    h.wait_text("Installation du core");
    bot.wait_held(&mut h);
    h.change_config(|c| {
        c.core_options
            .insert("other_core".into(), table(&[("mine", "1")]));
    });
    bot.release();
    h.wait_text("Système ajouté");
    let options = saved(&root).core_options;
    assert_eq!(options["other_core"], table(&[("mine", "1")]));
    assert_eq!(options["fic_core"], table(&[("fic_color", "on")]));
}

#[cfg(unix)]
#[test]
fn a_pipe_is_refused_without_waiting_for_it() {
    let _guard = lock();
    let root = root();
    let made = std::process::Command::new("mkfifo")
        .arg(root.outside.join("pipe.toml"))
        .status()
        .unwrap();
    assert!(made.success());
    let mut h = harness(&root, Config::default());
    import(&mut h, "pipe.toml");
    h.wait_text("Import impossible");
    assert!(drawn(&h).contains("fichier ordinaire"));
}

#[test]
fn what_happens_during_the_questions_is_checked_again() {
    let _guard = lock();
    // A switch of the same machine begins.
    let text = exported(
        &draft("mysnes", FIC, &["fic"], &["zz_absent"]),
        Config::default(),
    );
    let root = root();
    offer(&root, "machine.toml", &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, "machine.toml");
    h.wait_text("Importer sans installer");
    open_switch(&root);
    let mine = std::fs::read(definition(&root, "mysnes")).unwrap();
    h.click("Importer sans installer");
    h.wait_text("Import impossible");
    assert!(drawn(&h).contains("Une bascule de « mysnes »"));
    assert_eq!(std::fs::read(definition(&root, "mysnes")).unwrap(), mine);
}

#[test]
fn a_database_taken_during_the_questions_is_refused() {
    let _guard = lock();
    let text = exported(&fic(), Config::default());
    let root = root();
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.wait_text("Importer sans installer");
    add(&root, &draft("zzother", FIC, &["oth"], &["zz_absent"]));
    let before = snapshot(&root.dirs.root);
    h.click("Importer sans installer");
    h.wait_text("double emploi avec une machine déjà ajoutée : System zzother");
    assert_eq!(snapshot(&root.dirs.root), before);
}

#[test]
fn a_replaced_machine_keeps_its_first_core_which_has_the_saves() {
    let _guard = lock();
    // The file knows only another core, and no identification database.
    let text = exported(&draft("zzfic", FIC, &["fic"], &["zz_b"]), Config::default());
    let root = root();
    if !install(&root, "zz_a") || !install(&root, "zz_b") {
        return;
    }
    let mut mine = draft("zzfic", FIC, &["fic"], &["zz_a"]);
    mine.dats = vec![DatSource::NoIntro];
    add(&root, &mine);
    let games = root.dirs.root.join("roms").join("zzfic");
    std::fs::create_dir_all(&games).unwrap();
    std::fs::write(games.join("Fic Game.fic"), b"rom").unwrap();
    let save = root.dirs.saves.join("zz_a").join("Fic Game.srm");
    std::fs::create_dir_all(save.parent().unwrap()).unwrap();
    std::fs::write(&save, b"progress").unwrap();
    offer(&root, FILE, &text);
    let mut config = Config::default();
    for core in ["zz_a", "zz_b"] {
        let mine = &mut config.custom_systems;
        mine.content_accepted.insert(core.into());
        mine.works_for_me.insert(format!("{core}@zzfic"));
    }
    let mut h = harness(&root, config);
    import(&mut h, FILE);
    h.wait_text("Remplacer");
    let shown = drawn(&h);
    assert!(shown.contains("Ses cores restent les premiers"), "{shown}");
    h.click("Remplacer");
    h.wait_text("Système ajouté");
    wait_games(&mut h, &["Fic Game"]);
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    assert_eq!(catalog.custom("zzfic").unwrap().cores, ["zz_a", "zz_b"]);
    assert_eq!(catalog.system("zzfic").unwrap().dats, [DatSource::NoIntro]);
    drop(h);

    // The library again, on its games: Enter plays the selected one.
    let mut h = LibraryHarness::open(root.dirs.clone(), saved(&root));
    h.frame();
    let mut launched = h.key(egui::Key::Enter);
    let deadline = std::time::Instant::now() + WAIT;
    while launched.is_empty() {
        assert!(std::time::Instant::now() < deadline, "{}", drawn(&h));
        launched = h.frame();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(launched[0].core, "zz_a");
    assert_eq!(std::fs::read(&save).unwrap(), b"progress");
}

#[test]
fn the_question_about_a_missing_core_looks_at_the_cores_kept_too() {
    let _guard = lock();
    let text = exported(&draft("zzfic", FIC, &["fic"], &["zz_b"]), Config::default());
    let root = root();
    if !install(&root, "zz_a") {
        return;
    }
    add(&root, &draft("zzfic", FIC, &["fic"], &["zz_a"]));
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.click("Remplacer");
    h.wait_text("Système ajouté");
}

#[test]
fn a_machine_that_would_have_too_many_cores_is_refused() {
    let _guard = lock();
    let eight = |p: &str| (0..8).map(|i| format!("{p}{i}")).collect::<Vec<_>>();
    let mut theirs = fic();
    theirs.cores = eight("zz_t");
    let text = exported(&theirs, Config::default());
    let root = root();
    let mut mine = fic();
    mine.cores = eight("zz_m");
    add(&root, &mine);
    let mut h = harness(&root, Config::default());
    refused(&root, &mut h, &text, "ou de cores");
}

#[test]
fn a_replaced_machine_whose_own_core_is_missing_says_that_the_saves_will_not_be_found() {
    let _guard = lock();
    let text = exported(&draft("zzfic", FIC, &["fic"], &["zz_b"]), Config::default());
    let Some(bot) = buildbot(&["zz_a", "zz_b"], 200, false) else {
        return;
    };
    let root = root();
    assert!(install(&root, "zz_b"));
    add(&root, &draft("zzfic", FIC, &["fic"], &["zz_a"]));
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    h.set_buildbot(&bot.url());
    let before = snapshot(&root.dirs.root);
    let warning = "Sinon, ses jeux démarreront avec zz_b, sans retrouver leurs sauvegardes tant que zz_a n'est pas \
                   réinstallé.";
    import(&mut h, FILE);
    h.click("Remplacer");
    h.wait_text("Installer et importer");
    assert!(drawn(&h).contains(warning), "{}", drawn(&h));
    assert_eq!(h.focused().as_deref(), Some("Annuler"));
    h.key(egui::Key::Enter);
    assert_eq!(h.dialog(), DialogKind::None);
    assert_eq!(snapshot(&root.dirs.root), before);

    // Only the core that has the saves is installed.
    import(&mut h, FILE);
    h.click("Remplacer");
    h.click("Installer et importer");
    h.wait_text("Système ajouté");
    assert_eq!(bot.cores_asked(), ["zz_a"]);
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    assert_eq!(catalog.custom("zzfic").unwrap().cores, ["zz_a", "zz_b"]);
}

#[test]
fn a_core_in_place_that_does_not_exist_here_is_not_offered() {
    let _guard = lock();
    let text = exported(&draft("zzfic", FIC, &["fic"], &["zz_b"]), Config::default());
    for installed in [true, false] {
        let Some(bot) = buildbot(&["zz_b"], 200, false) else {
            return;
        };
        let root = root();
        if installed {
            install(&root, "zz_b");
        }
        add(&root, &draft("zzfic", FIC, &["fic"], &["zz_a"]));
        offer(&root, FILE, &text);
        let mut h = harness(&root, Config::default());
        h.set_buildbot(&bot.url());
        import(&mut h, FILE);
        h.click("Remplacer");
        // The list of cores was never read here: this is where it is.
        h.click("Installer et importer");
        h.wait_text("Aucun core en place n'existe pour ce système");
        assert!(!drawn(&h).contains("Installer et importer"));
        h.click("Annuler");
        // Known from now on.
        import(&mut h, FILE);
        h.click("Remplacer");
        h.wait_text("Aucun core en place n'existe pour ce système");
        let shown = drawn(&h);
        assert!(!shown.contains("Installer et importer"), "{shown}");
        let warning = if installed {
            "ses jeux démarreront avec zz_b, sans retrouver leurs sauvegardes"
        } else {
            "ses jeux démarreront avec zz_b une fois installé, sans retrouver leurs sauvegardes"
        };
        assert!(shown.contains(warning), "{shown}");
        assert_eq!(h.focused().as_deref(), Some("Annuler"));
        h.click("Importer sans installer");
        h.wait_text("Système ajouté");
        assert!(bot.cores_asked().is_empty());
    }
}

/// « Ne plus avertir » is a choice made for the BIOS files of one computer.
#[test]
fn the_warnings_turned_off_on_a_computer_stay_there() {
    let _guard = lock();
    let mut theirs = fic();
    theirs.ignored_firmware = vec!["theirs.rom".into()];
    let text = exported(&theirs, Config::default());
    assert!(!text.contains("theirs.rom"), "{text}");
    assert!(text.contains("ignored_firmware = []"), "{text}");

    // A file that has some all the same.
    let text = text.replace("ignored_firmware = []", "ignored_firmware = ['theirs.rom']");
    for (there, expected) in [(false, &[][..]), (true, &["mine.rom"][..])] {
        let root = root();
        if !install(&root, "fic_core") {
            return;
        }
        if there {
            let mut mine = fic();
            mine.ignored_firmware = vec!["mine.rom".into()];
            add(&root, &mine);
        }
        offer(&root, FILE, &text);
        let mut h = harness(&root, Config::default());
        import(&mut h, FILE);
        if there {
            h.click("Remplacer");
        }
        h.wait_text("Système ajouté");
        let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
        let got = CustomSystemDraft::from_custom(&catalog, "zzfic").unwrap();
        assert_eq!(got.ignored_firmware, expected, "{there}");
    }
}

#[test]
fn a_replaced_machine_keeps_what_the_file_does_not_say() {
    let _guard = lock();
    let mut theirs = draft("zzfic", FIC, &["fic"], &["fic_core"]);
    theirs.database = None;
    theirs.ignored_firmware = vec!["theirs.rom".into()];
    let text = exported(&theirs, Config::default());
    let root = root();
    if !install(&root, "fic_core") {
        return;
    }
    let mut mine = fic();
    mine.screenscraper = Some(12);
    mine.igdb = Some(34);
    mine.ignored_firmware = vec!["mine.rom".into()];
    add(&root, &mine);
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.click("Remplacer");
    h.wait_text("Système ajouté");
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    let got = CustomSystemDraft::from_custom(&catalog, "zzfic").unwrap();
    assert_eq!(got.database.as_deref(), Some(FIC));
    assert_eq!((got.screenscraper, got.igdb), (Some(12), Some(34)));
    assert_eq!(got.ignored_firmware, ["mine.rom"]);
}

// ---- added computers (design v8.6 §8) ------------------------------------------------------------------------

const TO_COMPUTER: &str = "Une version 8.5 ou plus ancienne ne pourra plus lire cette machine.";
const TO_CONSOLE: &str = "Les disquettes ne seront plus regroupées";

fn fic_computer() -> CustomSystemDraft {
    let mut computer = draft("zzfic", FIC, &["fic", "img"], &["fic_core"]);
    computer.computer = true;
    computer
}

#[test]
fn a_computer_goes_to_another_computer_in_an_envelope_of_format_2() {
    let _guard = lock();
    let text = exported(&fic_computer(), config_of_fic());
    let file: toml::Table = toml::from_str(&text).unwrap();
    assert_eq!(file["format"].as_integer(), Some(2), "{text}");
    assert_eq!(file["definition"]["format"].as_integer(), Some(4), "{text}");

    let root = root();
    if !install(&root, "fic_core") {
        return;
    }
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.wait_text("Système ajouté");
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    assert_eq!(
        CustomSystemDraft::from_custom(&catalog, "zzfic"),
        Some(fic_computer())
    );
    assert_eq!(saved(&root).input.keyboard, config_of_fic().input.keyboard);
}

#[test]
fn replacing_a_machine_of_another_nature_warns_first() {
    let _guard = lock();
    let cartridge = draft("zzfic", FIC, &["fic"], &["fic_core"]);
    for (mine, theirs, warning, format, extensions) in [
        (
            &cartridge,
            fic_computer(),
            TO_COMPUTER,
            4,
            vec!["fic", "img"],
        ),
        // The images of hard disks of the computer in place do not follow into a console.
        (
            &fic_computer(),
            cartridge.clone(),
            TO_CONSOLE,
            1,
            vec!["fic"],
        ),
    ] {
        let text = exported(&theirs, Config::default());
        let root = root();
        if !install(&root, "fic_core") {
            return;
        }
        add(&root, mine);
        offer(&root, FILE, &text);
        let mut h = harness(&root, Config::default());
        import(&mut h, FILE);
        h.wait_text("Remplacer");
        assert!(drawn(&h).contains(warning), "{}", drawn(&h));
        h.click("Remplacer");
        h.wait_text("Système ajouté");
        let written = std::fs::read_to_string(definition(&root, "zzfic")).unwrap();
        assert!(
            written.starts_with(&format!("format = {format}\n")),
            "{written}"
        );
        let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
        let got = CustomSystemDraft::from_custom(&catalog, "zzfic").unwrap();
        assert_eq!(got.extensions, extensions, "{written}");
    }
}

const LOSES_IMG: &str = "Les jeux en .img ne seront plus dans la bibliothèque";

#[test]
fn replacing_a_computer_with_img_by_a_console_says_its_games_leave_the_library() {
    let _guard = lock();
    let cartridge = draft("zzfic", FIC, &["fic"], &["fic_core"]);
    let mut without_img = fic_computer();
    without_img.extensions = vec!["fic".into()];
    let text = exported(&cartridge, Config::default());
    for (mine, said) in [(fic_computer(), true), (without_img, false)] {
        let root = root();
        if !install(&root, "fic_core") {
            return;
        }
        add(&root, &mine);
        offer(&root, FILE, &text);
        let mut h = harness(&root, Config::default());
        import(&mut h, FILE);
        h.wait_text("Remplacer");
        assert_eq!(drawn(&h).contains(LOSES_IMG), said, "{}", drawn(&h));
    }
}

#[test]
fn replacing_a_machine_of_the_same_nature_gives_no_warning() {
    let _guard = lock();
    let text = exported(&fic_computer(), Config::default());
    let root = root();
    if !install(&root, "fic_core") {
        return;
    }
    add(&root, &fic_computer());
    offer(&root, FILE, &text);
    let mut h = harness(&root, Config::default());
    import(&mut h, FILE);
    h.wait_text("Remplacer");
    let shown = drawn(&h);
    assert!(
        !shown.contains(TO_COMPUTER) && !shown.contains(TO_CONSOLE),
        "{shown}"
    );
}
