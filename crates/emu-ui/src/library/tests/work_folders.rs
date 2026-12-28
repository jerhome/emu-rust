//! The kept copy of a game: reset in the game, deleted from its « Infos » window (design v8.6 section 5.5).

use std::time::{Duration, Instant};

use super::added_computers::{CORE, MACHINE, Table, table};
use super::*;
use crate::app::App;
use crate::ui::CopyKind;

const INFO: &str = "supported_extensions = \"dsk\"";
const LOST: &str = "Ce que le jeu y a écrit sera perdu";
const ADDED_TOO: &str =
    "Ce que le jeu y a écrit sera perdu, y compris sur les disquettes ajoutées.";
const WERE_COMPUTER: &str = "Les états sauvegardés quand cette machine était un ordinateur, s'il y en a, ne se \
                             chargeront plus.";
const GONE: &str = "L'original est introuvable ou ne peut pas être vérifié : cette copie est peut-être la dernière.";
const STATES: &str = "Les états sauvegardés faits avec cette copie ne se chargeront plus.";
const DELETE: &str = "Supprimer";
/// A pad has no Tab: from « Fermer », left reaches the buttons of the window; then right, in the question.
const BACKWARD: [Key; 1] = [Key::ArrowLeft];
const FORWARD: [Key; 1] = [Key::ArrowRight];

/// What the core of `added_computers` does, in a child process of this module.
fn in_child(test: &str, extensions: &str, also: &[(&str, &str)]) -> bool {
    let mut envs = vec![
        ("MOCK_EXTENSIONS", extensions),
        ("MOCK_WRITE_CONTENT", "1"),
        ("MOCK_WRITE_ENTRIES", "1"),
    ];
    envs.extend(also);
    super::in_child(module_path!(), test, &envs)
}

fn once(name: &str) -> (String, usize) {
    (name.to_owned(), 1)
}

/// As the menu and then the library do it.
fn reset(mut app: App) {
    assert!(app.can_reset_disks(), "nothing to reset from");
    let restart = app.reset_restart().unwrap();
    drop(app);
    assert!(restart.apply().unwrap(), "nothing deleted");
}

#[test]
fn a_working_copy_can_be_reset_without_a_disk_interface() {
    let test = "a_working_copy_can_be_reset_without_a_disk_interface";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    t.put("Game.dsk", b"disk");
    t.scan();
    let before = t.originals();
    drop(t.session());
    let mut app = t.session();
    assert!(app.emulator().disks().is_none(), "the core has no drive");
    assert_eq!(app.kept_copy(), Some(CopyKind::Computer));
    assert_eq!(t.written_copies(), [("Game.dsk".to_owned(), 2)]);
    let saved = t.dirs.saves.join(CORE).join("Game.srm");
    std::fs::write(&saved, b"other save").unwrap();
    // A save disk of the core: « the other saves of the game are kept ».
    let core_save = saved.with_file_name("Game.save.adf");
    std::fs::write(&core_save, b"core save").unwrap();
    app.set_core_saves(crate::app::CoreGameFiles {
        dir: t.dirs.saves.join(CORE),
        content_name: "Game".to_owned(),
        patterns: vec!["{game}.save*.adf".to_owned()],
        adopt_marker: None,
    });
    reset(app);
    drop(t.session());
    assert_eq!(t.written_copies(), [once("Game.dsk")], "from the original");
    assert_eq!(t.originals(), before);
    assert!(
        saved.exists() && core_save.exists(),
        "the other saves are kept"
    );
}

#[test]
fn a_cartridge_starts_over_only_from_a_copy_that_was_there() {
    let test = "a_cartridge_starts_over_only_from_a_copy_that_was_there";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], false, INFO);
    t.put("Game.dsk", b"rom");
    t.scan();
    let before = t.originals();
    let mut app = t.session();
    assert_eq!(app.kept_copy(), None, "a copy made at this launch");
    assert!(!app.can_reset_disks());
    drop(app);
    let app = t.session();
    assert_eq!(app.kept_copy(), Some(CopyKind::Cartridge));
    reset(app);
    drop(t.session());
    assert_eq!(t.written_copies(), [once("Game.dsk")]);
    assert_eq!(t.originals(), before);
}

/// The keyboard belongs to an added computer, as to the official ones: not to an added console.
#[test]
fn the_keyboard_of_an_added_computer_is_its_own() {
    let test = "the_keyboard_of_an_added_computer_is_its_own";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let profile = format!("{CORE}@{MACHINE}");
    let mut t = table(&["dsk"], true, INFO);
    assert!(crate::is_computer_profile(&profile));
    assert!(!crate::is_computer_profile(&format!("{CORE}@atarist")));
    t.define(&["dsk"], false);
    assert!(!crate::is_computer_profile(&profile));
}

/// Scanned, and the game of this title selected.
fn select(t: &mut Table, title: &str) -> GameId {
    let options = ScanOptions {
        roots: vec![t.dirs.root.join("roms")],
        ..ScanOptions::default()
    };
    let db = t.h.ui.db.as_mut().unwrap();
    db.scan(&options, &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    t.h.ui.reload_games();
    let found = t.h.ui.games.iter().find(|g| g.title == title);
    let id = found.expect("scanned").id;
    t.h.ui.refilter(Some(id));
    id
}

/// `Game` and `Other`, both played once; the folders of their copies.
fn played(t: &mut Table) -> [PathBuf; 2] {
    for title in ["Other", "Game"] {
        t.put(&format!("{title}.dsk"), title.as_bytes());
        select(t, title);
        drop(t.session());
    }
    let folder = |name: &str| t.dirs.saves.join(CORE).join(format!("{name}.disks"));
    [folder("Game"), folder("Other")]
}

fn infos(t: &mut Table) {
    select(t, "Game");
    t.h.ui.open_infos();
    t.h.frame(Vec::new());
}

fn contents(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = super::added_computers::files_under(folder)
        .into_iter()
        .map(|p| (p.clone(), std::fs::read(p).unwrap()))
        .collect();
    files.sort();
    files
}

/// The label of the button that deletes the copy, if the window has one.
fn delete_button(t: &mut Table) -> Option<String> {
    let shown = t.h.read();
    let line = shown.lines().find(|l| l.starts_with("Supprimer la copie"));
    line.map(str::to_owned)
}

/// Presses the button and answers « Supprimer », then waits for the end of the work.
fn delete(t: &mut Table) -> String {
    let button = delete_button(t).expect("a button");
    t.h.focus(&button, &BACKWARD);
    t.h.key(Key::Enter);
    t.h.read();
    t.h.focus(DELETE, &FORWARD);
    t.h.key(Key::Enter);
    wait(t)
}

/// Until the deletion is over.
fn wait(t: &mut Table) -> String {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let shown = t.h.read();
        if !shown.contains("Suppression…") {
            return shown;
        }
        assert!(Instant::now() < deadline, "never over");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_kept_copy_is_deleted_from_the_infos_of_the_game() {
    let test = "a_kept_copy_is_deleted_from_the_infos_of_the_game";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    for computer in [true, false] {
        let mut t = table(&["dsk"], computer, INFO);
        let [own, other] = played(&mut t);
        let before = t.originals();
        let others = contents(&other);
        let save = own.with_file_name("Game.srm");
        std::fs::write(&save, b"other save").unwrap();
        infos(&mut t);
        let button = delete_button(&mut t).expect("a button");
        assert!(
            button.starts_with("Supprimer la copie de travail de Acme ("),
            "{button}"
        );
        assert!(
            button.contains("octets") || button.contains("Ko"),
            "{button}"
        );
        t.h.focus(&button, &BACKWARD);
        t.h.key(Key::Enter);
        let asked = t.h.read();
        assert!(asked.contains(LOST), "{asked}");
        assert_eq!(asked.contains(STATES), computer, "{asked}");
        assert_eq!(asked.contains(ADDED_TOO), computer, "{asked}");
        assert_eq!(asked.contains(WERE_COMPUTER), !computer, "{asked}");
        assert!(asked.contains("Les autres sauvegardes du jeu sont gardées."));
        // The safe answer has the focus, and Escape is the same.
        t.h.key(Key::Enter);
        assert!(own.is_dir(), "cancelled");
        t.h.read();
        t.h.focus(&button, &BACKWARD);
        t.h.key(Key::Enter);
        t.h.key(Key::Escape);
        assert!(own.is_dir() && delete_button(&mut t).is_some());

        let after = delete(&mut t);
        assert!(after.contains("Copie de travail supprimée."), "{after}");
        assert!(!own.exists());
        assert_eq!(delete_button(&mut t), None);
        assert_eq!(contents(&other), others, "the copy of another game");
        assert_eq!(t.originals(), before);
        assert!(save.exists());
    }
}

#[test]
fn only_an_added_machine_offers_to_delete_a_copy() {
    let test = "only_an_added_machine_offers_to_delete_a_copy";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    played(&mut t);
    let id = select(&mut t, "Game");
    let game = t.h.ui.games.iter_mut().find(|g| g.id == id).unwrap();
    game.system = "atarist".to_owned();
    t.h.ui.open_infos();
    t.h.frame(Vec::new());
    assert_eq!(delete_button(&mut t), None);
}

#[test]
fn a_copy_used_elsewhere_is_left_whole() {
    let test = "a_copy_used_elsewhere_is_left_whole";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    let [own, _] = played(&mut t);
    // The other window.
    select(&mut t, "Game");
    let running = t.session();
    t.h.ui.game_over(None, None);
    let before = contents(&own);
    infos(&mut t);
    let after = delete(&mut t);
    assert!(
        after.contains("La copie de travail n'a pas été supprimée"),
        "{after}"
    );
    assert!(after.contains("utilisées par une autre fenêtre"), "{after}");
    assert_eq!(contents(&own), before);
    assert!(delete_button(&mut t).is_some());
    drop(running);
}

#[test]
fn a_deletion_that_fails_says_so_and_leaves_the_copy() {
    use std::os::unix::fs::PermissionsExt as _;
    let test = "a_deletion_that_fails_says_so_and_leaves_the_copy";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    let [own, _] = played(&mut t);
    let before = contents(&own);
    let core = own.parent().unwrap().to_owned();
    let mode = |m| std::fs::set_permissions(&core, std::fs::Permissions::from_mode(m)).unwrap();
    infos(&mut t);
    mode(0o555);
    // Root writes anyway: nothing to see then. Only the first write of the deletion (its mark) is made to fail:
    // nothing short of another user makes the renaming alone fail.
    if std::fs::write(core.join("probe"), b"").is_ok() {
        mode(0o755);
        eprintln!("skipped: this user writes into a read-only folder (root)");
        return;
    }
    let after = delete(&mut t);
    mode(0o755);
    assert!(
        after.contains("La copie de travail n'a pas été supprimée"),
        "{after}"
    );
    assert_eq!(contents(&own), before);
}

/// Asked and answered « Supprimer » up to the question; `before` runs while it is shown.
fn delete_after(t: &mut Table, before: &dyn Fn()) -> String {
    let button = delete_button(t).expect("a button");
    t.h.focus(&button, &BACKWARD);
    t.h.key(Key::Enter);
    t.h.read();
    before();
    t.h.focus(DELETE, &FORWARD);
    t.h.key(Key::Enter);
    wait(t)
}

/// The copy may be the last one of a game whose file is gone: neither of the two ways deletes it.
#[test]
fn a_copy_without_its_original_is_not_deleted() {
    let test = "a_copy_without_its_original_is_not_deleted";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    let [own, _] = played(&mut t);
    let original = t.dirs.root.join("roms").join(MACHINE).join("Game.dsk");
    let before = contents(&own);
    // Gone while the question is shown.
    infos(&mut t);
    let gone = || std::fs::remove_file(&original).unwrap();
    let after = delete_after(&mut t, &gone);
    assert!(after.contains(GONE), "{after}");
    assert_eq!(contents(&own), before);
    // Already gone when it is asked: no question at all.
    let button = delete_button(&mut t).expect("a button");
    t.h.focus(&button, &BACKWARD);
    t.h.key(Key::Enter);
    let shown = t.h.read();
    assert!(shown.contains(GONE) && !shown.contains(LOST), "{shown}");
    assert_eq!(contents(&own), before);
}

#[test]
fn a_game_is_not_reset_once_its_file_is_gone() {
    let test = "a_game_is_not_reset_once_its_file_is_gone";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    let original = t.put("Game.dsk", b"disk");
    t.scan();
    let folder = t.dirs.saves.join(CORE).join("Game.disks");
    // Gone after the confirmation, before the deletion.
    let app = t.session();
    let restart = app.reset_restart().unwrap();
    drop(app);
    std::fs::remove_file(&original).unwrap();
    let before = contents(&folder);
    let why = restart
        .reset_and_report("Game", Clone::clone)
        .expect("refused");
    assert!(
        why.shown(Lang::Fr).contains(GONE),
        "{}",
        why.shown(Lang::Fr)
    );
    assert_eq!(contents(&folder), before);
    // Gone while the game runs: the confirmation is refused.
    std::fs::write(&original, b"disk").unwrap();
    let app = t.session();
    std::fs::remove_file(&original).unwrap();
    let why = app.reset_restart().expect_err("refused");
    assert!(
        format!("{why:?}").contains("introuvable")
            || format!("{why:?}").contains("cannot be found"),
        "{why:?}"
    );
}

#[test]
fn a_disk_of_a_playlist_that_is_gone_keeps_the_copy() {
    let test = "a_disk_of_a_playlist_that_is_gone_keeps_the_copy";
    if !in_child(test, "dsk|m3u", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, "supported_extensions = \"dsk|m3u\"");
    t.put("A.dsk", b"a");
    let second = t.put("B.dsk", b"bb");
    t.put("Game.m3u", b"A.dsk\nB.dsk\n");
    t.scan();
    drop(t.session());
    let folder = t.dirs.saves.join(CORE).join("Game.disks");
    let before = contents(&folder);
    infos(&mut t);
    let gone = || std::fs::remove_file(&second).unwrap();
    let after = delete_after(&mut t, &gone);
    assert!(after.contains(GONE), "{after}");
    assert_eq!(contents(&folder), before);
    // All there again: the playlist and its disks are deleted as one copy.
    std::fs::write(&second, b"bb").unwrap();
    let after = delete(&mut t);
    assert!(after.contains("Copie de travail supprimée."), "{after}");
    assert!(!folder.exists());
}

#[test]
fn a_disk_added_in_the_game_is_told_and_protected() {
    let test = "a_disk_added_in_the_game_is_told_and_protected";
    if !in_child(test, "dsk", &[("MOCK_DISK", "ext")]) {
        return;
    }
    let info = "supported_extensions = \"dsk\"\ndisk_control = \"true\"";
    let mut t = table(&["dsk"], true, info);
    t.put("Game.dsk", b"disk");
    t.scan();
    // Outside the folder of the machine: not another game of it.
    let added = t.dirs.root.join("Extra.dsk");
    std::fs::write(&added, b"extra").unwrap();
    let mut app = t.session();
    app.add_disk_from_menu(added.clone());
    drop(app);
    infos(&mut t);
    let button = delete_button(&mut t).expect("a button");
    t.h.focus(&button, &BACKWARD);
    t.h.key(Key::Enter);
    let asked = t.h.read();
    assert!(asked.contains(ADDED_TOO), "{asked}");
    t.h.key(Key::Escape);
    t.h.key(Key::Escape);
    // Its file gone, its copy may be the last one.
    let mut app = t.session();
    std::fs::remove_file(&added).unwrap();
    assert!(app.can_reset_disks());
    assert!(app.reset_restart().is_err());
}

/// Only the manifest of the folder knows a disk added in the game.
#[test]
fn the_infos_protect_the_copy_of_a_lost_added_disk() {
    let test = "the_infos_protect_the_copy_of_a_lost_added_disk";
    if !in_child(test, "dsk", &[("MOCK_DISK", "ext")]) {
        return;
    }
    let info = "supported_extensions = \"dsk\"\ndisk_control = \"true\"";
    let mut t = table(&["dsk"], true, info);
    t.put("Game.dsk", b"disk");
    t.scan();
    let added = t.dirs.root.join("Extra.dsk");
    std::fs::write(&added, b"extra").unwrap();
    let mut app = t.session();
    app.add_disk_from_menu(added.clone());
    drop(app);
    let folder = t.dirs.saves.join(CORE).join("Game.disks");
    let before = contents(&folder);
    // Gone while the question is shown.
    infos(&mut t);
    let gone = || std::fs::remove_file(&added).unwrap();
    let after = delete_after(&mut t, &gone);
    assert!(after.contains(GONE), "{after}");
    assert_eq!(contents(&folder), before);
    // Already gone, then a manifest that says nothing: no question at all.
    let manifest = folder.join(".emu-rust-disks");
    let good = std::fs::read(&manifest).unwrap();
    for garbage in [false, true] {
        if garbage {
            std::fs::write(&added, b"extra").unwrap();
            std::fs::write(&manifest, b"garbage").unwrap();
        }
        let before = contents(&folder);
        let button = delete_button(&mut t).expect("a button");
        t.h.focus(&button, &BACKWARD);
        t.h.key(Key::Enter);
        let shown = t.h.read();
        assert!(shown.contains(GONE) && !shown.contains(LOST), "{shown}");
        assert_eq!(contents(&folder), before);
    }
    // Everything is back.
    std::fs::write(&manifest, good).unwrap();
    let after = delete(&mut t);
    assert!(after.contains("Copie de travail supprimée."), "{after}");
    assert!(!folder.exists());
}

const DRIVE: &str = "supported_extensions = \"dsk\"\ndisk_control = \"true\"";
const NAMED: &str = "« Extra.dsk » sera effacée aussi. Son fichier d'origine n'est pas connu : cette copie est peut-être \
                     la seule.";

/// `Game`, whose folder also has the copy of `Extra.dsk`, removed from the list in an earlier session. The folder.
fn with_a_removed_disk(t: &mut Table) -> PathBuf {
    t.put("Game.dsk", b"disk");
    t.scan();
    let added = t.dirs.root.join("Extra.dsk");
    std::fs::write(&added, b"extra").unwrap();
    let folder = t.dirs.saves.join(CORE).join("Game.disks");
    let mut app = t.session();
    app.add_disk_from_menu(added.clone());
    app.forget_disk(&folder.join("Extra.dsk"), false);
    drop(app);
    std::fs::remove_file(&added).unwrap();
    folder
}

fn refused(restart: &crate::app::Restart) {
    let why = restart
        .reset_and_report("Game", Clone::clone)
        .expect("refused");
    let why = why.shown(Lang::Fr);
    assert!(why.contains(GONE), "{why}");
}

/// Removed from the list, its copy kept, then taken back or not: the player gives it up only if he was told.
#[test]
fn a_copy_without_a_source_is_reset_only_once_it_was_named() {
    let test = "a_copy_without_a_source_is_reset_only_once_it_was_named";
    if !in_child(test, "dsk", &[("MOCK_DISK", "ext")]) {
        return;
    }
    for taken_back in [false, true] {
        let mut t = table(&["dsk"], true, DRIVE);
        let folder = with_a_removed_disk(&mut t);
        let copy = folder.join("Extra.dsk");
        let aside = t.dirs.root.join("aside");
        let mut app = t.session();
        if taken_back {
            let mut disks = app.emulator().disks().unwrap();
            disks.adopt_orphan("Extra.dsk").unwrap();
        }
        // The question that the player reads does not name it.
        std::fs::rename(&copy, &aside).unwrap();
        assert!(app.can_reset_disks() && app.last_copies.is_empty());
        let early = app.reset_restart().unwrap();
        std::fs::rename(&aside, &copy).unwrap();
        assert!(app.reset_restart().is_err(), "taken back: {taken_back}");
        assert!(app.can_reset_disks());
        assert_eq!(app.last_copies, ["Extra.dsk"]);
        let told = app.reset_restart().unwrap();
        drop(app);
        let before = contents(&folder);
        refused(&early);
        assert_eq!(contents(&folder), before);
        assert_eq!(told.reset_and_report("Game", Clone::clone), None);
        assert!(!folder.exists());
    }
}

/// Another window plays `Game`.
fn played_elsewhere(folder: &Path) -> std::fs::File {
    let lock = std::fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.with_file_name(".Game.disks.lock"))
        .unwrap();
    lock.lock_shared().unwrap();
    lock
}

/// It then removes a disk from its list, keeps the copy, and closes: the question answered here did not name it.
#[test]
fn a_copy_that_appears_while_the_deletion_waits_is_kept() {
    let test = "a_copy_that_appears_while_the_deletion_waits_is_kept";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    let [folder, _] = played(&mut t);
    let copy = folder.join("Extra.dsk");
    // From the game.
    select(&mut t, "Game");
    let restart = t.session().reset_restart().unwrap();
    let other = played_elsewhere(&folder);
    let shown = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            let why = restart.reset_and_report("Game", Clone::clone);
            why.map(|m| m.shown(Lang::Fr).to_string())
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(!waiting.is_finished());
        std::fs::write(&copy, b"extra").unwrap();
        drop(other);
        waiting.join().unwrap().expect("refused")
    });
    assert!(shown.contains(GONE), "{shown}");
    assert!(copy.is_file());
    std::fs::remove_file(&copy).unwrap();
    // From the library.
    infos(&mut t);
    let button = delete_button(&mut t).expect("a button");
    t.h.focus(&button, &BACKWARD);
    t.h.key(Key::Enter);
    t.h.read();
    let other = played_elsewhere(&folder);
    t.h.focus(DELETE, &FORWARD);
    t.h.key(Key::Enter);
    std::thread::sleep(Duration::from_millis(200));
    assert!(t.h.read().contains("Suppression…"));
    std::fs::write(&copy, b"extra").unwrap();
    drop(other);
    let after = wait(&mut t);
    assert!(after.contains(GONE), "{after}");
    assert!(copy.is_file());
}

/// A disk that the game no longer has, still in the folder.
#[test]
fn a_reset_protects_every_copy_of_the_folder() {
    let test = "a_reset_protects_every_copy_of_the_folder";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    t.put("Game.dsk", b"disk");
    t.scan();
    let folder = t.dirs.saves.join(CORE).join("Game.disks");
    let app = t.session();
    let early = app.reset_restart().unwrap();
    let gone = t.dirs.root.join("Second.dsk");
    let mut lines = std::fs::read_to_string(folder.join(".emu-rust-disks")).unwrap();
    lines += &format!("set\tSecond.dsk\t\t6\t-\t00000000\t{}\n", gone.display());
    std::fs::write(folder.join(".emu-rust-disks"), lines).unwrap();
    std::fs::write(folder.join("Second.dsk"), b"second").unwrap();
    assert!(app.reset_restart().is_err());
    drop(app);
    let before = contents(&folder);
    refused(&early);
    assert_eq!(contents(&folder), before);
}

#[test]
fn a_disk_taken_back_from_the_menu_is_named_at_once() {
    let test = "a_disk_taken_back_from_the_menu_is_named_at_once";
    if !in_child(test, "dsk", &[("MOCK_DISK", "ext")]) {
        return;
    }
    let mut t = table(&["dsk"], true, DRIVE);
    with_a_removed_disk(&mut t);
    let mut app = t.session();
    app.adopt_orphan("Extra.dsk");
    assert_eq!(app.last_copies, ["Extra.dsk"]);
    let copy = t.dirs.saves.join(CORE).join("Game.disks/Extra.dsk");
    app.forget_disk(&copy, false);
    assert_eq!(app.last_copies, ["Extra.dsk"], "removed, kept");
}

#[test]
fn an_unreadable_folder_is_not_reset() {
    let test = "an_unreadable_folder_is_not_reset";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    t.put("Game.dsk", b"disk");
    t.scan();
    let folder = t.dirs.saves.join(CORE).join("Game.disks");
    let app = t.session();
    let early = app.reset_restart().unwrap();
    std::fs::write(folder.join(".emu-rust-disks"), b"garbage").unwrap();
    assert!(app.reset_restart().is_err());
    drop(app);
    let before = contents(&folder);
    refused(&early);
    assert_eq!(contents(&folder), before);
}

/// The disks were added under another core file, or before an update of the core.
#[test]
fn without_a_disk_interface_an_added_disk_is_still_protected() {
    let test = "without_a_disk_interface_an_added_disk_is_still_protected";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    t.put("Game.dsk", b"disk");
    t.scan();
    drop(t.session());
    let folder = t.dirs.saves.join(CORE).join("Game.disks");
    let added = t.dirs.root.join("Extra.dsk");
    let mut lines = std::fs::read_to_string(folder.join(".emu-rust-disks")).unwrap();
    lines += &format!("added\tExtra.dsk\t\t5\t-\t00000000\t{}\n", added.display());
    std::fs::write(folder.join(".emu-rust-disks"), lines).unwrap();
    std::fs::write(folder.join("Extra.dsk"), b"extra").unwrap();
    let mut app = t.session();
    assert!(app.emulator().disks().is_none(), "the core has no drive");
    assert!(app.can_reset_disks());
    assert!(app.reset_restart().is_err());
    // Its file is back, then gone after the confirmation.
    std::fs::write(&added, b"extra").unwrap();
    let restart = app.reset_restart().unwrap();
    drop(app);
    std::fs::remove_file(&added).unwrap();
    let before = contents(&folder);
    refused(&restart);
    assert_eq!(contents(&folder), before);
    std::fs::write(&added, b"extra").unwrap();
    assert_eq!(restart.reset_and_report("Game", Clone::clone), None);
    assert!(!folder.exists());
}

#[test]
fn the_infos_name_a_copy_without_a_source_before_deleting_it() {
    let test = "the_infos_name_a_copy_without_a_source_before_deleting_it";
    if !in_child(test, "dsk", &[("MOCK_DISK", "ext")]) {
        return;
    }
    for taken_back in [false, true] {
        let mut t = table(&["dsk"], true, DRIVE);
        let folder = with_a_removed_disk(&mut t);
        if taken_back {
            t.session().adopt_orphan("Extra.dsk");
        }
        let before = contents(&folder);
        // The answer that has the focus deletes nothing, nor does Escape.
        infos(&mut t);
        let button = delete_button(&mut t).expect("a button");
        for no in [Key::Enter, Key::Escape] {
            t.h.focus(&button, &BACKWARD);
            t.h.key(Key::Enter);
            let asked = t.h.read();
            assert!(asked.contains(NAMED), "taken back: {taken_back}: {asked}");
            t.h.key(no);
            t.h.read();
            assert_eq!(contents(&folder), before);
        }
        // There again while a question that does not name it is shown.
        let copy = folder.join("Extra.dsk");
        let aside = t.dirs.root.join("aside");
        std::fs::rename(&copy, &aside).unwrap();
        let back = || std::fs::rename(&aside, &copy).unwrap();
        let after = delete_after(&mut t, &back);
        assert!(after.contains(GONE), "{after}");
        assert_eq!(contents(&folder), before);
        let after = delete(&mut t);
        assert!(after.contains("Copie de travail supprimée."), "{after}");
        assert!(!folder.exists());
    }
}

/// As on a network share: nothing tells whether another window plays.
#[test]
fn without_locks_the_infos_do_not_delete_a_copy() {
    let test = "without_locks_the_infos_do_not_delete_a_copy";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    let [own, _] = played(&mut t);
    let lock = own.with_file_name(".Game.disks.lock");
    std::fs::remove_file(&lock).unwrap();
    std::fs::create_dir(&lock).unwrap();
    let before = contents(&own);
    infos(&mut t);
    let after = delete(&mut t);
    assert!(
        after.contains("impossible de vérifier que le jeu est fermé"),
        "{after}"
    );
    assert_eq!(contents(&own), before);
    // In the game, « Réinitialiser » still works.
    select(&mut t, "Game");
    reset(t.session());
    assert!(!own.exists());
}

#[test]
fn a_dos_core_resets_its_saves_under_an_added_machine_too() {
    let test = "a_dos_core_resets_its_saves_under_an_added_machine_too";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    t.put("Game.dsk", b"disk");
    t.scan();
    let mut app = t.session();
    let save = t.dirs.saves.join(CORE).join("Game.pure.zip");
    std::fs::write(&save, b"changes").unwrap();
    app.pretend_dos();
    app.set_core_saves(crate::app::CoreGameFiles {
        dir: t.dirs.saves.join(CORE),
        content_name: "Game".to_owned(),
        patterns: vec!["{game}.pure.zip".to_owned()],
        adopt_marker: None,
    });
    let restart = app.reset_restart().unwrap();
    drop(app);
    assert!(restart.apply().unwrap());
    assert!(!save.exists(), "« the saves of this game will be erased »");
}

/// Two cores played the game, one of them on two versions of its file: a button each, dated when a core has two.
#[test]
fn every_copy_of_a_game_has_its_own_button() {
    let test = "every_copy_of_a_game_has_its_own_button";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    t.put("Game.dsk", b"disk");
    t.scan();
    drop(t.session());
    t.put("Game.dsk", b"a longer disk");
    t.scan();
    drop(t.session());
    let first = t.dirs.saves.join(CORE);
    let (one, two) = (first.join("Game.disks"), first.join("Game (2).disks"));
    assert!(one.is_dir() && two.is_dir());
    // Another core with the same saves.
    let second = t.dirs.saves.join("other_core");
    copy_folder(&first, &second);
    infos(&mut t);
    let shown = t.h.read();
    let buttons: Vec<&str> = shown
        .lines()
        .filter(|l| l.starts_with("Supprimer la copie"))
        .collect();
    assert_eq!(buttons.len(), 4, "{shown}");
    let of = |core: &str| buttons.iter().filter(|b| b.contains(core)).count();
    assert_eq!(
        (of("de travail de Acme, "), of("de travail de other_core, ")),
        (2, 2)
    );
    assert!(
        buttons.iter().all(|b| b.contains(" UTC (")),
        "dated: {buttons:?}"
    );
    let after = delete(&mut t);
    assert!(after.contains("Copie de travail supprimée."), "{after}");
    let left = [
        &one,
        &two,
        &second.join("Game.disks"),
        &second.join("Game (2).disks"),
    ];
    assert_eq!(left.iter().filter(|f| f.is_dir()).count(), 3);
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(|e| e.unwrap()) {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn a_state_of_a_deleted_copy_is_refused() {
    let test = "a_state_of_a_deleted_copy_is_refused";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, INFO);
    t.put("Game.dsk", b"disk");
    t.scan();
    let mut app = t.session();
    app.emulator().save_state(1).unwrap();
    drop(app);
    infos(&mut t);
    delete(&mut t);
    let mut app = t.session();
    let refused = app.emulator().load_state(1);
    assert!(
        matches!(refused, Err(emu_runtime::RuntimeError::StateOfOtherWorkDir)),
        "{refused:?}"
    );
}
