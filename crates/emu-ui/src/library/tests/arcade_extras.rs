//! Sounds, « Infos », tidying and export of the arcade games (design v8.5 sections 11 and 12).

use std::time::{Duration, Instant};

use emu_library::{Catalog, CustomSystemDraft};
use emu_runtime::JoypadButton;
use winit::keyboard::KeyCode;

use super::arcade_launch::{READS_BOTH, READS_ZIP, Room, one_launch, room, zip};
use super::home_screen::{click_text, focused};
use super::*;
use crate::keyboard::KeyMap;
use crate::library::arcade_samples::{
    MAX_SAMPLES, SamplesError, add_hooked, add_samples, add_within, samples_path,
};
use crate::library::tidy::Stage;

fn core(id: &str) -> CoreId {
    CoreId::new(id).unwrap()
}

#[test]
fn each_core_with_a_list_reads_its_sounds_in_its_own_folder() {
    let system = Path::new("system");
    let path = |id: &str, name: &str| samples_path(system, &core(id), name);
    let fbneo = system.join("fbneo").join("samples").join("gunfight.zip");
    assert_eq!(path("fbneo", "gunfight"), Some(fbneo));
    let mame = system.join("mame2003-plus").join("samples");
    assert_eq!(
        path("mame2003_plus", "GunFight"),
        Some(mame.join("gunfight.zip"))
    );
    assert_eq!(path("acme_arcade", "gunfight"), None);
    for hostile in ["", "..", "a/b", "a\\b", "a.b"] {
        assert_eq!(path("fbneo", hostile), None, "{hostile:?}");
    }
}

/// A folder with the archive of the user, and the place where the core reads it.
struct Sounds {
    _tmp: tempfile::TempDir,
    mine: PathBuf,
    dest: PathBuf,
}

fn sounds(file: &str, bytes: &[u8]) -> Sounds {
    let tmp = tempfile::tempdir().unwrap();
    let mine = tmp.path().join(file);
    std::fs::write(&mine, bytes).unwrap();
    let dest = tmp.path().join("system").join("gunfight.zip");
    Sounds {
        _tmp: tmp,
        mine,
        dest,
    }
}

fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten();
    let mut names: Vec<_> = entries
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn the_archive_of_the_sounds_is_copied_under_its_name_in_lower_case() {
    let archive = zip(&[("shot.wav", b"bang")]);
    let s = sounds("GunFight.ZIP", &archive);
    assert_eq!(add_samples(&s.mine, &s.dest, false), Ok(()));
    assert_eq!(names(s.dest.parent().unwrap()), ["gunfight.zip"]);
    assert_eq!(std::fs::read(&s.dest).unwrap(), archive);
    assert_eq!(std::fs::read(&s.mine).unwrap(), archive);
}

#[test]
fn a_wrong_file_is_refused_and_nothing_is_written() {
    let archive = zip(&[("shot.wav", b"bang")]);
    let refused = |file: &str, bytes: &[u8], max: u64| {
        let s = sounds(file, bytes);
        let result = add_within(&s.mine, &s.dest, false, max);
        assert!(!s.dest.parent().unwrap().exists());
        assert_eq!(std::fs::read(&s.mine).unwrap(), bytes);
        result
    };
    let wrong = SamplesError::WrongName {
        expected: "gunfight.zip".into(),
    };
    for file in ["gunfight2.zip", "gunfight.7z", "gunfight"] {
        assert_eq!(refused(file, &archive, MAX_SAMPLES), Err(wrong.clone()));
    }
    let fake = refused("gunfight.zip", b"not a zip", MAX_SAMPLES);
    assert_eq!(fake, Err(SamplesError::NotAnArchive));
    let len = archive.len() as u64;
    let large = refused("gunfight.zip", &archive, len - 1);
    assert_eq!(large, Err(SamplesError::TooLarge));
    let s = sounds("gunfight.zip", &archive);
    assert_eq!(add_within(&s.mine, &s.dest, false, len), Ok(()));
    assert_eq!(MAX_SAMPLES, 268_435_456);
    let folder = s.mine.parent().unwrap().join("other").join("gunfight.zip");
    std::fs::create_dir_all(&folder).unwrap();
    assert_eq!(
        add_samples(&folder, &s.dest, true),
        Err(SamplesError::NotAnArchive)
    );
}

#[test]
fn sounds_already_there_are_replaced_only_when_asked() {
    let archive = zip(&[("shot.wav", b"bang")]);
    let s = sounds("gunfight.zip", &archive);
    std::fs::create_dir_all(s.dest.parent().unwrap()).unwrap();
    std::fs::write(&s.dest, b"old").unwrap();
    assert_eq!(
        add_samples(&s.mine, &s.dest, false),
        Err(SamplesError::Exists)
    );
    assert_eq!(std::fs::read(&s.dest).unwrap(), b"old");
    assert_eq!(add_samples(&s.mine, &s.dest, true), Ok(()));
    assert_eq!(std::fs::read(&s.dest).unwrap(), archive);
    assert_eq!(names(s.dest.parent().unwrap()), ["gunfight.zip"]);
}

#[test]
fn a_copy_that_fails_leaves_no_temporary_file() {
    let s = sounds("gunfight.zip", &zip(&[("shot.wav", b"bang")]));
    // A folder that is not empty cannot be replaced by a file, on any system.
    std::fs::create_dir_all(s.dest.join("kept")).unwrap();
    let result = add_samples(&s.mine, &s.dest, true);
    assert!(matches!(result, Err(SamplesError::Io(_))), "{result:?}");
    assert_eq!(names(s.dest.parent().unwrap()), ["gunfight.zip"]);
    assert_eq!(names(&s.dest), ["kept"]);
}

#[test]
fn the_copy_left_by_a_killed_program_goes_and_no_other_file_does() {
    let s = sounds("gunfight.zip", &zip(&[("shot.wav", b"bang")]));
    let folder = s.dest.parent().unwrap();
    std::fs::create_dir_all(folder).unwrap();
    // The name of the copy under way, the same at every start of the program.
    let ours = ".gunfight.zip.emu-rust-partial.zip";
    let theirs = [".gunfight.zip.12.tmp", "notes.tmp", "other.zip"];
    for file in theirs.iter().chain([&ours]) {
        std::fs::write(folder.join(file), b"left").unwrap();
    }
    assert_eq!(add_samples(&s.mine, &s.dest, false), Ok(()));
    let mut kept = [&theirs[..], &["gunfight.zip"]].concat();
    kept.sort_unstable();
    assert_eq!(names(folder), kept);
}

#[test]
fn an_archive_shortened_during_the_copy_replaces_nothing() {
    let s = sounds("gunfight.zip", &zip(&[("shot.wav", b"bang")]));
    std::fs::create_dir_all(s.dest.parent().unwrap()).unwrap();
    std::fs::write(&s.dest, b"good").unwrap();
    let shorten = || std::fs::write(&s.mine, b"PK").unwrap();
    let result = add_hooked(&s.mine, &s.dest, true, MAX_SAMPLES, &shorten);
    assert!(matches!(result, Err(SamplesError::Io(_))), "{result:?}");
    assert_eq!(std::fs::read(&s.dest).unwrap(), b"good");
    assert_eq!(names(s.dest.parent().unwrap()), ["gunfight.zip"]);
}

#[test]
fn a_copy_that_is_no_longer_an_archive_replaces_nothing() {
    let archive = zip(&[("shot.wav", b"bang")]);
    let s = sounds("gunfight.zip", &archive);
    std::fs::create_dir_all(s.dest.parent().unwrap()).unwrap();
    std::fs::write(&s.dest, b"good").unwrap();
    // As long as before.
    let spoil = || std::fs::write(&s.mine, vec![0; archive.len()]).unwrap();
    let result = add_hooked(&s.mine, &s.dest, true, MAX_SAMPLES, &spoil);
    assert_eq!(result, Err(SamplesError::NotAnArchive));
    assert_eq!(std::fs::read(&s.dest).unwrap(), b"good");
    assert_eq!(names(s.dest.parent().unwrap()), ["gunfight.zip"]);
}

#[test]
fn an_archive_of_more_entries_than_the_reader_takes_is_refused() {
    let entries = |count: usize| {
        let names: Vec<String> = (0..count).map(|i| format!("{i}.wav")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
        sounds("gunfight.zip", &zip(&files))
    };
    let most = emu_library::archive::MAX_7Z_ENTRIES;
    let s = entries(most);
    assert_eq!(add_samples(&s.mine, &s.dest, false), Ok(()));
    let s = entries(most + 1);
    let result = add_samples(&s.mine, &s.dest, false);
    assert_eq!(result, Err(SamplesError::NotAnArchive));
    assert!(!s.dest.exists());
}

const FBNEO: &str = "fbneo";
const MAME: &str = "mame2003_plus";

fn in_child(test: &str) -> bool {
    super::in_child(module_path!(), test, &[("MOCK_EXTENSIONS", "zip|7z")])
}

/// A `<game>` of a list: its attributes, its title, the file it needs, then what else the list says.
fn listed(attributes: &str, title: &str, rom: (&str, &[u8]), more: &str) -> String {
    let (name, size, crc) = (rom.0, rom.1.len(), crc32fast::hash(rom.1));
    format!(
        "<game {attributes}><description>{title}</description>\n\
         <rom name=\"{name}\" size=\"{size}\" crc=\"{crc:08x}\"/>{more}</game>\n"
    )
}

/// The list of `core`, as if it was downloaded.
fn list(r: &Room, core: &str, games: &[String]) {
    let xml = format!(
        "<?xml version=\"1.0\"?>\n<datafile>\n{}</datafile>\n",
        games.concat()
    );
    std::fs::create_dir_all(r.dirs.arcade_lists()).unwrap();
    std::fs::write(r.dirs.arcade_lists().join(format!("{core}.xml")), xml).unwrap();
}

/// The scan of the interface, which compares the archives with the lists.
fn check(r: &mut Room) {
    let options = ScanOptions {
        roots: vec![r.dirs.root.join("roms")],
        arcade_lists: Some(r.dirs.arcade_lists()),
        system_dir: Some(r.dirs.system.clone()),
        ..ScanOptions::default()
    };
    let db = r.h.ui.db.as_mut().unwrap();
    db.scan(&options, &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    r.h.ui.reload_games();
}

fn select(r: &mut Room, archive: &Path) {
    r.h.ui.dialog = None;
    let game = r.h.ui.games.iter().find(|g| g.path == archive);
    let id = game.expect("in the library").id;
    r.h.ui.refilter(Some(id));
    r.h.ui.focus = Some(Focus::Grid);
}

/// The lines of « Infos » about the files of the arcade game, in `l`.
fn arcade_lines(r: &mut Room, archive: &Path, l: Lang) -> Vec<String> {
    select(r, archive);
    r.h.ui.open_infos();
    let Some(Dialog::Infos(infos)) = &r.h.ui.dialog else {
        panic!("no window");
    };
    let lines = infos.lines(l);
    let files = lines
        .iter()
        .position(|line| line.starts_with("Fichiers") || line.starts_with("Files"));
    lines[files.expect("files") + 1..].to_vec()
}

const DATA: &[u8] = b"program";

/// FinalBurn Neo has all of « gunfight », says it emulates it badly and wants sounds; MAME wants another file.
/// « slug » lacks its BIOS under both. « other » is in no list.
fn three_games(r: &mut Room) -> [PathBuf; 3] {
    let bios = listed(
        "isbios=\"yes\" name=\"board\"",
        "Board",
        ("b1", b"bios"),
        "",
    );
    let slug = listed("name=\"slug\" romof=\"board\"", "Slug", ("s1", DATA), "");
    let slug = slug.replace(
        "</game>",
        &format!(
            "<rom name=\"b1\" size=\"4\" crc=\"{:08x}\"/></game>",
            crc32fast::hash(b"bios")
        ),
    );
    let more = "<sample name=\"shot\"/><driver status=\"preliminary\"/>";
    let fine = listed("name=\"gunfight\"", "Gun Fight", ("g1", DATA), more);
    let older = listed("name=\"gunfight\"", "Gun Fight", ("g0", b"older"), "");
    list(r, FBNEO, &[bios.clone(), slug.clone(), fine]);
    list(r, MAME, &[bios, slug, older]);
    let games = [
        r.put("", "gunfight.zip", &zip(&[("g1", DATA)])),
        r.put("", "slug.zip", &zip(&[("s1", DATA)])),
        r.put("", "other.zip", &zip(&[("o1", DATA)])),
    ];
    check(r);
    games
}

#[test]
fn infos_says_what_each_core_finds_and_what_the_list_warns_of() {
    if !in_child("infos_says_what_each_core_finds_and_what_the_list_warns_of") {
        return;
    }
    let mut r = room(&[FBNEO, MAME]);
    r.install(FBNEO, READS_ZIP);
    let [gunfight, slug, other] = three_games(&mut r);
    assert_eq!(
        arcade_lines(&mut r, &gunfight, Lang::Fr),
        [
            "Contrôle des fichiers :",
            "- fbneo : tous les fichiers",
            "- mame2003_plus : autre version, à installer",
            "D'après sa liste, fbneo émule mal ce jeu.",
            "Sons à part : absents (gunfight.zip). Le jeu démarre sans eux.",
        ]
    );
    assert_eq!(
        arcade_lines(&mut r, &gunfight, Lang::En),
        [
            "File check:",
            "- fbneo: all files present",
            "- mame2003_plus: other version, to install",
            "According to its list, fbneo does not emulate this game well.",
            "Separate sounds: missing (gunfight.zip). The game starts without them.",
        ]
    );
    // What is missing is that of the core used.
    let lines = arcade_lines(&mut r, &slug, Lang::Fr);
    assert_eq!(lines[1], "- fbneo : BIOS absent");
    assert!(lines[3].contains("absent ou incomplet pour fbneo : board.zip."));
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert_eq!(
        arcade_lines(&mut r, &other, Lang::Fr)[1..],
        [
            "- fbneo : jeu absent de sa liste",
            "- mame2003_plus : jeu absent de sa liste, à installer",
            "other.zip n'est pas dans la liste de fbneo : ses fichiers ne sont pas contrôlés. Le jeu peut \
             démarrer quand même.",
        ]
    );
    assert!(
        arcade_lines(&mut r, &other, Lang::En)[3]
            .starts_with("other.zip is not in the list of fbneo")
    );
}

#[test]
fn infos_says_why_files_were_not_checked_and_takes_the_core_of_the_game() {
    if !in_child("infos_says_why_files_were_not_checked_and_takes_the_core_of_the_game") {
        return;
    }
    let mut r = room(&[MAME, "acme_arcade"]);
    r.install(MAME, READS_BOTH);
    let tanks = listed("name=\"tanks\"", "Tanks", ("t1", DATA), "");
    list(&r, MAME, &[tanks]);
    let game = r.put_7z("tanks.7z");
    check(&mut r);
    let lines = arcade_lines(&mut r, &game, Lang::Fr);
    assert_eq!(
        lines[1..],
        [
            "- mame2003_plus : fichiers non contrôlés",
            "- acme_arcade : à installer",
            "mame2003_plus n'a pas pu contrôler les fichiers : l'archive est illisible, sa liste n'est pas \
             encore là, ou ce core ne lit pas ce format.",
        ]
    );
    // A core without a list: nothing to say of it.
    r.install("acme_arcade", READS_BOTH);
    let id = r.h.ui.games.iter().find(|g| g.path == game).unwrap().id;
    let db = r.h.ui.db.as_mut().unwrap();
    db.set_arcade_core(id, Some("acme_arcade")).unwrap();
    r.h.ui.reload_games();
    let lines = arcade_lines(&mut r, &game, Lang::Fr);
    assert_eq!(
        lines[1..],
        [
            "- mame2003_plus : fichiers non contrôlés",
            "- acme_arcade : retenu"
        ]
    );
}

// ---- by the keys of a pad alone: arrows, Enter, Escape -------------------------------------------------------

/// Frames until a text holds `part`: the folder is read and the archive copied in the background.
fn until(r: &mut Room, part: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !r.h.read().contains(part) {
        assert!(
            Instant::now() < deadline,
            "never drawn: {part}\n{}",
            r.h.read()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// From the grid: the pane below it, then its « Infos ».
fn infos_by_keys(r: &mut Room, archive: &Path) {
    select(r, archive);
    r.h.frame(Vec::new());
    r.h.focus("Infos", &[Key::ArrowDown, Key::ArrowRight]);
    r.h.key(Key::Enter);
    r.h.frame(Vec::new());
    assert!(matches!(r.h.ui.dialog, Some(Dialog::Infos(_))));
}

/// Goes to « Ajouter les sons… » of the open window, then to `file` of the browser.
fn choose_sounds(r: &mut Room, file: &str) {
    r.h.focus("Ajouter les sons…", &[Key::ArrowLeft]);
    r.h.key(Key::Enter);
    until(r, file);
    // Down then back up: the folder is listed by another thread, so the first file may get the focus before or after
    // the first press.
    use Key::{ArrowDown as Down, ArrowUp as Up};
    r.h.focus(file, &[Down, Down, Up, Up, Up]);
    r.h.key(Key::Enter);
}

#[test]
fn the_sounds_are_added_and_replaced_from_infos_with_the_keys_of_a_pad() {
    if !in_child("the_sounds_are_added_and_replaced_from_infos_with_the_keys_of_a_pad") {
        return;
    }
    let mut r = room(&[FBNEO, MAME]);
    r.install(FBNEO, READS_ZIP);
    let [gunfight, ..] = three_games(&mut r);
    let mine = tempfile::tempdir().unwrap();
    let chosen = mine.path().join("gunfight.zip");
    let first = zip(&[("shot.wav", b"bang")]);
    std::fs::write(&chosen, &first).unwrap();
    std::fs::write(mine.path().join("other.zip"), &first).unwrap();
    r.h.ui.custom_systems.browse_from = Some(mine.path().to_owned());
    let installed = r
        .dirs
        .system
        .join("fbneo")
        .join("samples")
        .join("gunfight.zip");

    infos_by_keys(&mut r, &gunfight);
    choose_sounds(&mut r, "other.zip");
    until(&mut r, "il faut « gunfight.zip »");
    assert!(!installed.exists());

    choose_sounds(&mut r, "gunfight.zip");
    until(&mut r, "Les sons ont été ajoutés.");
    assert_eq!(std::fs::read(&installed).unwrap(), first);
    let shown = r.h.read();
    assert!(
        shown.contains("Sons à part : présents (gunfight.zip)"),
        "{shown}"
    );

    let second = zip(&[("shot.wav", b"boom")]);
    std::fs::write(&chosen, &second).unwrap();
    // The safe answer has the keyboard; Escape cancels too.
    for cancel in [Key::Enter, Key::Escape] {
        choose_sounds(&mut r, "gunfight.zip");
        until(&mut r, "gunfight.zip est déjà là");
        assert_eq!(focused(&mut r.h), "Annuler");
        r.h.key(cancel);
        r.h.frame(Vec::new());
        assert!(
            r.h.read().contains("Contrôle des fichiers"),
            "back to the window"
        );
        assert_eq!(std::fs::read(&installed).unwrap(), first);
    }
    choose_sounds(&mut r, "gunfight.zip");
    until(&mut r, "gunfight.zip est déjà là");
    r.h.focus("Remplacer", &[Key::ArrowRight]);
    r.h.key(Key::Enter);
    until(&mut r, "Les sons ont été ajoutés.");
    assert_eq!(std::fs::read(&installed).unwrap(), second);
    r.h.key(Key::Escape);
    assert!(r.h.ui.dialog.is_none());
}

#[test]
fn launch_with_opens_from_infos_with_the_keys_of_a_pad() {
    if !in_child("launch_with_opens_from_infos_with_the_keys_of_a_pad") {
        return;
    }
    let mut r = room(&[FBNEO, MAME]);
    r.install(FBNEO, READS_ZIP);
    r.install(MAME, READS_ZIP);
    let [gunfight, ..] = three_games(&mut r);
    infos_by_keys(&mut r, &gunfight);
    r.h.focus("Lancer avec…", &[Key::ArrowLeft]);
    r.h.key(Key::Enter);
    r.h.frame(Vec::new());
    assert!(matches!(r.h.ui.dialog, Some(Dialog::ArcadeCores(_))));
    r.h.focus("fbneo : tous les fichiers", &[Key::ArrowDown, Key::ArrowUp]);
    let launched = one_launch(r.h.key(Key::Enter)).expect("launched");
    assert_eq!(launched.core.as_str(), FBNEO);
    assert!(r.h.ui.dialog.is_none());
}

// ---- tidying ------------------------------------------------------------------------------------------------

#[test]
fn the_tidying_offers_a_game_of_another_system_to_the_arcade_and_warns_of_its_saves() {
    if !in_child("the_tidying_offers_a_game_of_another_system_to_the_arcade_and_warns_of_its_saves")
    {
        return;
    }
    let mut r = room(&[FBNEO]);
    r.install(FBNEO, READS_ZIP);
    list(
        &r,
        FBNEO,
        &[listed("name=\"outrun\"", "Out Run", ("o1.gba", DATA), "")],
    );
    // Outside the folder of a system, taken for a Game Boy Advance game because of what it holds.
    let roms = r.dirs.root.join("roms");
    std::fs::create_dir_all(&roms).unwrap();
    std::fs::write(roms.join("outrun.zip"), zip(&[("o1.gba", DATA)])).unwrap();
    check(&mut r);
    assert_eq!(r.h.ui.games.iter().filter(|g| g.system == "gba").count(), 1);

    let ctx = r.h.ctx.clone();
    r.h.ui.start_tidy(&ctx);
    until(&mut r, "Attention : ce jeu passe de");
    let Stage::Preview(preview) = &r.h.ui.tidy.stage else {
        panic!("a preview");
    };
    let [unit] = preview.plan.units.as_slice() else {
        panic!("{:?}", preview.plan.units);
    };
    assert_eq!(unit.system.as_deref(), Some("arcade"));
    assert_eq!(unit.system_change, Some(("gba".into(), "arcade".into())));
    assert!(preview.checked.contains(&unit.id));
}

// ---- export and import --------------------------------------------------------------------------------------

fn settings(tmp: tempfile::TempDir, dirs: &DataDirs, config: Config, files: &Path) -> Harness {
    let load = crate::publish_catalog(dirs);
    assert!(load.problems.is_empty(), "{:?}", load.problems);
    let mut h = Harness {
        _tmp: tmp,
        ui: LibraryUi::open(dirs.clone(), config, false),
        ctx: egui::Context::default(),
    };
    crate::ui::apply_style(&h.ctx);
    h.ui.custom_systems.browse_from = Some(files.to_owned());
    h.ui.open_settings(crate::ui::tabs::SettingsTab::Custom);
    h.frame(Vec::new());
    h
}

/// The data folder of another computer.
fn computer() -> (tempfile::TempDir, DataDirs) {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = DataDirs::under(&std::fs::canonicalize(tmp.path()).unwrap());
    dirs.create_all().unwrap();
    (tmp, dirs)
}

/// Frames until a text holds `part`. A unit test publishes the catalog itself.
fn wait(h: &mut Harness, part: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let ctx = h.ctx.clone();
        h.ui.publish_if_due(&ctx);
        if h.read().contains(part) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "never drawn: {part}\n{}",
            h.read()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn click(h: &mut Harness, label: &str) {
    wait(h, label);
    click_text(h, label);
}

const FILE: &str = "arcade.emu-rust.toml";

/// The arcade machine of a computer with `cores`, exported into `files`.
fn exported(cores: &[&str], files: &Path) -> (CustomSystemDraft, String, Config) {
    let mut r = room(cores);
    let mut config = r.h.ui.config.clone();
    config.set_keymap(
        "fbneo@arcade",
        KeyMap::new(vec![(KeyCode::KeyX, 0, JoypadButton::A)]),
    );
    r.h.ui.config = config.clone();
    let mine = draft(&r.dirs);
    let mut h = settings(tempfile::tempdir().unwrap(), &r.dirs, config.clone(), files);
    click(&mut h, "Exporter…");
    click(&mut h, "Exporter dans ce dossier");
    wait(&mut h, "Machine exportée");
    let text = std::fs::read_to_string(files.join(FILE)).unwrap();
    (mine, text, config)
}

fn draft(dirs: &DataDirs) -> CustomSystemDraft {
    let catalog = Catalog::load(&dirs.custom_systems).catalog;
    CustomSystemDraft::from_custom(&catalog, "arcade").expect("the machine")
}

fn write_machine(dirs: &DataDirs, draft: &CustomSystemDraft) {
    std::fs::create_dir_all(&dirs.custom_systems).unwrap();
    emu_library::write_custom(&dirs.custom_systems, draft, &Catalog::official()).unwrap();
}

/// The core and its `.info`; nothing is loaded.
fn fake_core(dirs: &DataDirs, core: &str) {
    let info = dirs.cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(
        info.join(format!("{core}_libretro.info")),
        format!("display_name = \"{core}\"\nsupported_extensions = \"zip\"\n"),
    )
    .unwrap();
    let file = format!("{core}_libretro{}", std::env::consts::DLL_SUFFIX);
    std::fs::write(dirs.cores.join(file), b"not loaded").unwrap();
}

#[test]
fn the_arcade_machine_comes_back_on_another_computer_and_takes_its_lists() {
    if !in_child("the_arcade_machine_comes_back_on_another_computer_and_takes_its_lists") {
        return;
    }
    let files = tempfile::tempdir().unwrap();
    let (mine, text, sent) = exported(&[FBNEO, MAME], files.path());
    assert!(text.contains("format = 3"), "{text}");

    let (tmp, other) = computer();
    fake_core(&other, FBNEO);
    let mut h = settings(tmp, &other, Config::default(), files.path());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = rt.block_on(wiremock::MockServer::start());
    h.ui.dat_base_url = format!("{}/", server.uri());
    h.ui.dat_http.allow_loopback_http = true;
    click(&mut h, "Importer…");
    click(&mut h, FILE);
    wait(&mut h, "Système ajouté");
    let deadline = Instant::now() + Duration::from_secs(30);
    let asked = || rt.block_on(server.received_requests()).unwrap().len();
    while asked() < 2 {
        assert!(Instant::now() < deadline, "the lists were never asked for");
        h.frame(Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(draft(&other), mine);
    let got = Config::load(&other.config_file).unwrap();
    assert_eq!(got.input.keyboard, sent.input.keyboard);
}

#[test]
fn replacing_the_arcade_machine_unites_the_cores_in_their_order() {
    if !in_child("replacing_the_arcade_machine_unites_the_cores_in_their_order") {
        return;
    }
    let files = tempfile::tempdir().unwrap();
    let (mut theirs, _, _) = exported(&[FBNEO], files.path());

    let (tmp, other) = computer();
    theirs.cores = vec![MAME.into(), "acme_arcade".into()];
    write_machine(&other, &theirs);
    fake_core(&other, MAME);
    let mut h = settings(tmp, &other, Config::default(), files.path());
    h.ui.dat_base_url = "http://127.0.0.1:9/".into();
    click(&mut h, "Importer…");
    click(&mut h, FILE);
    click(&mut h, "Remplacer");
    wait(&mut h, "Système ajouté");
    assert_eq!(draft(&other).cores, [FBNEO, MAME, "acme_arcade"]);
}

#[test]
fn a_refused_arcade_file_says_why_in_both_languages() {
    if !in_child("a_refused_arcade_file_says_why_in_both_languages") {
        return;
    }
    let files = tempfile::tempdir().unwrap();
    let (_, text, _) = exported(&[FBNEO], files.path());
    let edited = text.replace(
        "id = \"arcade\"\n",
        "id = \"arcade\"\ndatabase = \"Zz - Fictional\"\n",
    );
    assert_ne!(edited, text);
    std::fs::write(files.path().join("refused.toml"), edited).unwrap();
    for (lang, button, why) in [
        (
            Lang::Fr,
            "Importer…",
            "la machine Arcade n'accepte pas le champ « database »",
        ),
        (
            Lang::En,
            "Import…",
            "the Arcade machine does not take the field \"database\"",
        ),
    ] {
        let (tmp, other) = computer();
        let mut config = Config::default();
        config.ui.language = Some(lang);
        let mut h = settings(tmp, &other, config, files.path());
        click(&mut h, button);
        click(&mut h, "refused.toml");
        wait(&mut h, why);
    }
}

#[test]
fn the_causes_of_a_refused_import_are_in_both_languages() {
    if !in_child("the_causes_of_a_refused_import_are_in_both_languages") {
        return;
    }
    let files = tempfile::tempdir().unwrap();
    let (mut mine, _, _) = exported(&[FBNEO], files.path());
    for (lang, button, broken, too_many) in [
        (
            Lang::Fr,
            "Importer…",
            "la machine Arcade n'accepte pas le champ « database »",
            "du fichier (trop de cores)",
        ),
        (
            Lang::En,
            "Import…",
            "the Arcade machine does not take the field \"database\"",
            "of the file (too many cores)",
        ),
    ] {
        let (tmp, other) = computer();
        let mut config = Config::default();
        config.ui.language = Some(lang);
        let mut h = settings(tmp, &other, config, files.path());
        mine.cores = (0..32).map(|i| format!("core_{i}")).collect();
        write_machine(&other, &mine);
        click(&mut h, button);
        click(&mut h, FILE);
        wait(&mut h, too_many);

        let definition = other.custom_systems.join("arcade.toml");
        let text = std::fs::read_to_string(&definition).unwrap();
        let edited = text.replacen(
            "id = \"arcade\"\n",
            "id = \"arcade\"\ndatabase = \"Zz\"\n",
            1,
        );
        assert_ne!(edited, text);
        std::fs::write(&definition, edited).unwrap();
        h.key(Key::Escape);
        click(&mut h, button);
        click(&mut h, FILE);
        wait(&mut h, broken);
    }
}

#[test]
fn infos_says_that_the_name_of_an_archive_has_to_be_corrected() {
    if !in_child("infos_says_that_the_name_of_an_archive_has_to_be_corrected") {
        return;
    }
    let mut r = room(&[FBNEO]);
    r.install(FBNEO, READS_ZIP);
    list(
        &r,
        FBNEO,
        &[listed("name=\"outrun\"", "Out Run", ("o1", DATA), "")],
    );
    let game = r.put("", "OutRun.zip", &zip(&[("o1", DATA)]));
    check(&mut r);
    let lines = arcade_lines(&mut r, &game, Lang::Fr);
    assert_eq!(lines[1], "- fbneo : nom à corriger", "{lines:?}");
    assert_eq!(
        lines[2],
        "fbneo attend un nom en minuscules : outrun.zip. Renommez le fichier."
    );
}

#[test]
fn launch_with_of_infos_is_about_the_game_of_the_window() {
    if !in_child("launch_with_of_infos_is_about_the_game_of_the_window") {
        return;
    }
    let mut r = room(&[FBNEO]);
    r.install(FBNEO, READS_ZIP);
    let [gunfight, ..] = three_games(&mut r);
    let press = |r: &mut Room| {
        r.h.focus("Lancer avec…", &[Key::ArrowLeft]);
        let launched = one_launch(r.h.key(Key::Enter));
        r.h.frame(Vec::new());
        assert!(launched.is_none());
    };
    infos_by_keys(&mut r, &gunfight);
    // The selection moved under the window.
    r.h.ui.selected = (r.h.ui.selected + 1) % r.h.ui.visible.len();
    press(&mut r);
    assert!(matches!(r.h.ui.dialog, Some(Dialog::ArcadeCores(_))));
    assert!(r.h.read().contains("Gun Fight\n"));
    assert_eq!(r.h.ui.selected_game().map(|g| &g.path), Some(&gunfight));
    r.h.key(Key::Escape);

    // A scan took the game away.
    infos_by_keys(&mut r, &gunfight);
    r.h.ui.games.retain(|g| g.path != gunfight);
    r.h.ui.refilter(None);
    press(&mut r);
    assert!(r.h.ui.dialog.is_none(), "no other game is offered");
}
