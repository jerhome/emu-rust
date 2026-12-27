//! « Infos » window of the selected game (8.3).

use emu_assets::cores::CoreId;
use emu_library::DiscRegion;

use super::home_screen::{
    By, DEVICES, GRID, click_text, focused, hold, open_card_menu, open_computers, press, settled,
    shows, unknown_pad,
};
use super::*;
use crate::gamepad::NavKey;
use crate::library::home_text::INFOS;
use crate::library::infos::{region_tag, shown_path};

fn joined(parts: &[&str]) -> PathBuf {
    parts.iter().collect()
}

/// `<data>/roms/<parts>`.
fn rom(h: &Harness, parts: &[&str]) -> PathBuf {
    h.ui.dirs.root.join("roms").join(joined(parts))
}

/// The only game of the library, selected.
fn only(h: &mut Harness, game: Game) {
    h.ui.games = vec![game];
    h.ui.refilter(None);
}

fn plain(h: &Harness, system: &str, parts: &[&str], title: &str) -> Game {
    Game {
        path: rom(h, parts),
        title: title.to_owned(),
        ..game(1, system, "", None)
    }
}

/// The text of the window, opened on `game`.
fn lines_of(h: &mut Harness, game: Game, l: Lang) -> Vec<String> {
    only(h, game);
    h.ui.open_infos();
    lines(h, l)
}

fn lines(h: &Harness, l: Lang) -> Vec<String> {
    match &h.ui.dialog {
        Some(Dialog::Infos(infos)) => infos.lines(l),
        _ => panic!("no window"),
    }
}

/// The value of the line `label`.
fn value(lines: &[String], label: &str) -> String {
    let line = lines.iter().find_map(|line| line.strip_prefix(label));
    line.unwrap_or_else(|| panic!("{label} in {lines:?}"))
        .to_owned()
}

/// Descriptions of cores, and the files of `installed`: nothing is loaded.
fn with_cores(installed: &[&str]) -> Harness {
    let mut h = harness(false);
    let dirs = h.ui.dirs.clone();
    let info = dirs.cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    for (core, name, extensions) in [
        ("snes9x", "Snes9x", "smc|sfc"),
        ("bsnes", "bsnes", "smc|sfc"),
        ("genesis_plus_gx", "GPGX", "md|bin|cue|iso|chd|m3u|sms|gg"),
        (
            "picodrive",
            "PicoDrive",
            "md|bin|cue|iso|chd|m3u|sms|gg|32x",
        ),
        ("gambatte", "Gambatte", "gb|gbc"),
    ] {
        std::fs::write(
            info.join(format!("{core}_libretro.info")),
            format!("display_name = \"{name}\"\nsupported_extensions = \"{extensions}\"\n"),
        )
        .unwrap();
    }
    for core in installed {
        let file = format!("{core}_libretro{}", std::env::consts::DLL_SUFFIX);
        std::fs::write(dirs.cores.join(file), b"not loaded").unwrap();
    }
    h.ui = LibraryUi::open(dirs, h.ui.config.clone(), false);
    h
}

/// One frame: the texts, and what it copies.
fn frame(h: &mut Harness, events: Vec<Event>) -> (String, Vec<String>) {
    fn collect(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(t) => {
                out.push_str(t.galley.text());
                out.push('\n');
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }
    let raw = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        focused: true,
        events,
        ..RawInput::default()
    };
    let ui = &mut h.ui;
    let mut run = h.ctx.run_ui(raw, |root| {
        ui.show(root);
    });
    run.textures_delta.clear();
    let mut texts = String::new();
    run.shapes
        .iter()
        .for_each(|c| collect(&c.shape, &mut texts));
    let copied = run.platform_output.commands.into_iter();
    let copied = copied.filter_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text),
        _ => None,
    });
    (texts, copied.collect())
}

fn enter() -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .to_vec()
}

#[test]
fn the_window_names_the_game_and_gives_the_grid_back() {
    let mut h = harness(true);
    h.frame(Vec::new());
    h.key(Key::ArrowRight);
    let title = h.selected_title();
    for close in [Key::Enter, Key::Escape] {
        h.ui.open_infos();
        assert!(matches!(h.ui.dialog, Some(Dialog::Infos(_))));
        assert!(h.read().contains(&title));
        h.key(close);
        assert!(h.ui.dialog.is_none(), "{close:?}");
        h.frame(Vec::new());
        assert_eq!(h.selected_title(), title);
        assert_eq!(focused(&mut h), GRID);
    }
}

#[test]
fn nothing_opens_without_a_game() {
    let mut h = harness(true);
    h.ui.games.clear();
    h.ui.refilter(None);
    h.ui.open_infos();
    assert!(h.ui.dialog.is_none());
    for by in DEVICES {
        press(&mut h, by, NavKey::Info);
        assert!(h.ui.dialog.is_none(), "{by:?}");
    }
}

#[test]
fn a_simple_game_in_both_languages() {
    let mut h = with_cores(&["snes9x"]);
    let mut dune = plain(
        &h,
        "snes",
        &["snes", "Dune.sfc"],
        "Dune (USA, Europe) (Rev 1)",
    );
    dune.identification = Identification::Sha1;
    let fr = lines_of(&mut h, dune.clone(), Lang::Fr);
    let path = joined(&["snes", "Dune.sfc"]).display().to_string();
    let system = &emu_library::system("snes").unwrap().name;
    assert_eq!(
        fr,
        [
            "Titre : Dune (USA, Europe) (Rev 1)".to_owned(),
            format!("Système : {system}"),
            "Core utilisé : Snes9x".to_owned(),
            "Reconnu : par son contenu".to_owned(),
            "Région : USA, Europe".to_owned(),
            format!("Fichiers : {path}"),
        ]
    );
    assert_eq!(
        lines(&h, Lang::En),
        [
            "Title: Dune (USA, Europe) (Rev 1)".to_owned(),
            format!("System: {system}"),
            "Core used: Snes9x".to_owned(),
            "Recognized: by its content".to_owned(),
            "Region: USA, Europe".to_owned(),
            format!("Files: {path}"),
        ]
    );
}

#[test]
fn each_way_to_recognize_a_game() {
    for (identification, fr, en) in [
        (Identification::Sha1, "par son contenu", "by its content"),
        (
            Identification::Crc32Size,
            "par son contenu",
            "by its content",
        ),
        (
            Identification::Serial,
            "par le numéro de série du disque",
            "by the serial number of the disc",
        ),
        (
            Identification::Name,
            "par son nom de fichier",
            "by its file name",
        ),
        (Identification::Unknown, "non reconnu", "not recognized"),
    ] {
        let mut h = harness(false);
        let mut one = plain(&h, "snes", &["a.sfc"], "A");
        one.identification = identification;
        let shown = lines_of(&mut h, one, Lang::Fr);
        assert_eq!(value(&shown, "Reconnu : "), fr);
        assert_eq!(value(&lines(&h, Lang::En), "Recognized: "), en);
    }
}

#[test]
fn the_region_of_the_disc_then_the_mention_of_the_title() {
    let mut h = harness(false);
    let mut one = plain(&h, "megacd", &["a.cue"], "A (Korea)");
    one.region = Some(DiscRegion::Japan);
    let shown = lines_of(&mut h, one.clone(), Lang::Fr);
    assert_eq!(value(&shown, "Région : "), "Japon");
    assert_eq!(value(&lines(&h, Lang::En), "Region: "), "Japan");
    // Korea is not Japan.
    one.region = None;
    let shown = lines_of(&mut h, one.clone(), Lang::Fr);
    assert_eq!(value(&shown, "Région : "), "Korea");
    one.title = "A (Beta)".to_owned();
    let shown = lines_of(&mut h, one.clone(), Lang::Fr);
    assert_eq!(value(&shown, "Région : "), "inconnue");
    assert_eq!(value(&lines(&h, Lang::En), "Region: "), "unknown");
    // The name of a folder says nothing.
    one.is_dir = true;
    one.title = "A (Europe)".to_owned();
    let shown = lines_of(&mut h, one, Lang::Fr);
    assert_eq!(value(&shown, "Région : "), "inconnue");
}

#[test]
fn the_mention_of_a_region_is_found_among_the_others() {
    for (title, tag) in [
        ("Dune (USA, Europe) (Rev 1)", Some("USA, Europe")),
        ("Dune (Disk 1 of 2) (France)", Some("France")),
        ("Dune (Hong Kong)", Some("Hong Kong")),
        ("Dune (world)", Some("world")),
        ("Dune (Europe) (USA)", Some("Europe")),
        ("Dune (En,Fr,De)", None),
        ("Dune (USA, Beta)", None),
        ("Europe", None),
        ("Dune (USA", None),
        ("Dune ()", None),
        ("Dune ((Japan)", Some("Japan")),
        ("", None),
    ] {
        assert_eq!(region_tag(title), tag, "{title}");
    }
}

#[test]
fn a_cd_32x_says_who_marked_it() {
    let mut h = harness(false);
    let mut one = plain(&h, "megacd", &["A.chd"], "A");
    let shown = lines_of(&mut h, one.clone(), Lang::Fr);
    assert!(!shown.iter().any(|t| t.contains("32X")), "{shown:?}");
    h.ui.config.library.cd32x = vec!["a.chd".to_owned()];
    let shown = lines_of(&mut h, one.clone(), Lang::Fr);
    assert_eq!(value(&shown, "CD 32X : "), "marqué par vous");
    assert_eq!(value(&lines(&h, Lang::En), "32X CD: "), "marked by you");
    one.needs_32x = true;
    let shown = lines_of(&mut h, one, Lang::Fr);
    assert_eq!(value(&shown, "CD 32X : "), "détecté");
    assert_eq!(value(&lines(&h, Lang::En), "32X CD: "), "detected");
}

/// What comes after « Fichiers », one file per line.
fn files(lines: &[String]) -> Vec<String> {
    let at = lines.iter().position(|t| t.starts_with("Fichiers :"));
    let at = at.expect("the files");
    let first = lines[at].strip_prefix("Fichiers :").unwrap().trim();
    if first.is_empty() {
        let rest = lines[at + 1..].iter();
        rest.map(|t| t.strip_prefix("- ").unwrap().to_owned())
            .collect()
    } else {
        assert_eq!(lines.len(), at + 1);
        vec![first.to_owned()]
    }
}

#[test]
fn every_disc_once_with_and_without_a_playlist() {
    let mut h = harness(false);
    let disc = |n: u32| format!("G (Disk {n}).cue");
    let shown = |name: &str| joined(&["cd", name]).display().to_string();
    let discs = [1, 2, 3].map(|n| rom(&h, &["cd", &disc(n)]));
    let mut one = plain(&h, "megacd", &["cd", &disc(1)], "G");
    one.media = discs.to_vec();
    assert_eq!(
        files(&lines_of(&mut h, one.clone(), Lang::Fr)),
        [1, 2, 3].map(|n| shown(&disc(n)))
    );
    one.path = rom(&h, &["cd", "G.m3u"]);
    assert_eq!(
        files(&lines_of(&mut h, one, Lang::Fr)),
        ["G.m3u".to_owned(), disc(1), disc(2), disc(3)].map(|name| shown(&name))
    );
}

#[test]
fn an_archive_names_the_file_read_and_is_not_opened() {
    let mut h = harness(false);
    // It does not exist: opening it would fail.
    let mut one = plain(&h, "snes", &["snes", "Dune.zip"], "Dune");
    one.entry = Some("sub/Dune.sfc".to_owned());
    let path = joined(&["snes", "Dune.zip"]).display().to_string();
    // The entry is the one of the first archive only.
    let mut two = one.clone();
    two.media = vec![one.path.clone(), rom(&h, &["Dune 2.zip"])];
    let shown = lines_of(&mut h, two, Lang::Fr);
    assert_eq!(files(&shown)[1..], ["Dune 2.zip"]);
    let shown = lines_of(&mut h, one, Lang::Fr);
    assert_eq!(
        files(&shown),
        [format!("{path} — fichier lu : sub/Dune.sfc")]
    );
    assert_eq!(
        value(&lines(&h, Lang::En), "Files: "),
        format!("{path} — file read: sub/Dune.sfc")
    );
}

#[test]
fn a_dos_folder_is_shown_as_a_folder() {
    let mut h = harness(false);
    let mut one = plain(&h, "dos", &["dos", "Dune"], "Dune");
    one.is_dir = true;
    let shown = lines_of(&mut h, one, Lang::Fr);
    assert_eq!(
        files(&shown),
        [joined(&["dos", "Dune"]).display().to_string()]
    );
}

/// `/<parts>`, or `C:\<parts>`.
fn absolute(parts: &[&str]) -> PathBuf {
    let top = if cfg!(windows) { "C:\\" } else { "/" };
    Path::new(top).join(joined(parts))
}

#[test]
fn a_path_starts_at_the_deepest_folder_of_roms_or_is_a_name() {
    let roms = absolute(&["home", "me", "roms"]);
    let nested = roms.join("snes");
    let file = nested.join("rpg").join("Dune.sfc");
    let below = |parts: &[&str]| joined(parts).display().to_string();
    for roots in [
        vec![roms.clone(), nested.clone()],
        vec![nested.clone(), roms.clone()],
    ] {
        assert_eq!(shown_path(&file, &roots), below(&["rpg", "Dune.sfc"]));
    }
    let one = std::slice::from_ref(&roms);
    assert_eq!(shown_path(&file, one), below(&["snes", "rpg", "Dune.sfc"]));
    // Not a folder of ROMs: by its name, by its beginning, by its case.
    let other = absolute(&["home", "me", "other", "Dune.sfc"]);
    let longer = absolute(&["home", "me", "roms2", "Dune.sfc"]);
    let upper = absolute(&["home", "me", "ROMS", "Dune.sfc"]);
    for path in [other, longer, upper] {
        assert_eq!(shown_path(&path, one), "Dune.sfc");
    }
    assert_eq!(shown_path(&file, &[]), "Dune.sfc");
    // A folder of ROMs that is a game itself.
    assert_eq!(shown_path(&roms, one), "roms");
    // The whole disk as folder of ROMs: the path below it would be the full one.
    assert_eq!(shown_path(&file, &[absolute(&[])]), "Dune.sfc");
    let outside = roms.join("..").join("private").join("Dune.sfc");
    assert_eq!(shown_path(&outside, one), "Dune.sfc");
    // One line, whatever the name says.
    let odd = roms.join("Du\nne\u{202e}.sfc");
    assert_eq!(shown_path(&odd, one), "Du ne .sfc");
}

#[test]
fn neither_the_screen_nor_the_copy_says_where_the_data_are() {
    let mut h = harness(false);
    let mut one = plain(&h, "megacd", &["cd", "G.m3u"], "G");
    let elsewhere = h.ui.dirs.root.join("elsewhere");
    one.media = vec![rom(&h, &["cd", "G1.cue"]), elsewhere.join("G2.cue")];
    only(&mut h, one);
    h.ui.open_infos();
    let expected = lines(&h, Lang::Fr).join("\n");
    assert!(expected.contains("G2.cue"), "{expected}");
    assert!(!expected.contains("elsewhere"));
    let root = h.ui.dirs.root.display().to_string();
    frame(&mut h, Vec::new());
    let (texts, _) = frame(&mut h, Vec::new());
    assert!(texts.contains("G2.cue"), "{texts}");
    assert!(!texts.contains(&root), "{texts}");
    h.focus(crate::ui::text::COPY.get(Lang::Fr), &[Key::ArrowLeft]);
    let (_, copied) = frame(&mut h, enter());
    assert_eq!(copied, [expected]);
}

#[test]
fn the_core_is_the_preferred_one_and_may_be_missing() {
    let core = |h: &mut Harness, system: &str, l: Lang, label: &str| {
        let one = plain(h, system, &["a.sfc"], "A");
        value(&lines_of(h, one, l), label)
    };
    let mut h = with_cores(&["snes9x", "bsnes"]);
    let fr = "Core utilisé : ";
    assert_eq!(core(&mut h, "snes", Lang::Fr, fr), "Snes9x");
    h.ui.prefer_core(
        "Nintendo - Super Nintendo Entertainment System",
        CoreId::new("bsnes").unwrap(),
    );
    assert_eq!(core(&mut h, "snes", Lang::Fr, fr), "bsnes");

    let mut h = with_cores(&[]);
    assert_eq!(core(&mut h, "snes", Lang::Fr, fr), "Snes9x — non installé");
    assert_eq!(
        core(&mut h, "snes", Lang::En, "Core used: "),
        "Snes9x — not installed"
    );
    // A system of another version of emu-rust: its identifier, and no core.
    assert_eq!(core(&mut h, "gone", Lang::Fr, "Système : "), "gone");
    assert_eq!(core(&mut h, "gone", Lang::Fr, fr), "aucun core connu");
    assert_eq!(
        core(&mut h, "gone", Lang::En, "Core used: "),
        "no known core"
    );
}

/// The core that a launch asks for: to run the game, or to install.
fn launched(h: &mut Harness) -> (CoreId, bool) {
    h.ui.launch_selected();
    let events = h.frame(Vec::new());
    if let Some(LibraryEvent::Launch(request)) = events.into_iter().next() {
        return (request.core, true);
    }
    match h.ui.dialog.take() {
        Some(Dialog::Install { core, .. }) => (core, false),
        _ => panic!("no launch: {}", h.read()),
    }
}

#[test]
fn the_core_is_the_one_a_launch_would_choose() {
    for installed in [
        &[][..],
        &["snes9x", "gambatte", "picodrive"],
        &["genesis_plus_gx"],
    ] {
        let mut h = with_cores(installed);
        let games = h.ui.games.clone();
        let mut seen = 0;
        for one in games {
            only(&mut h, one.clone());
            let Some(core) = h.ui.game_core(&one) else {
                continue;
            };
            assert_eq!(launched(&mut h), core, "{}", one.title);
            seen += 1;
        }
        assert!(seen > 8, "{installed:?}: {seen}");
    }
    // A CD 32X marked by the player: not the core of the Mega CD.
    let mut h = with_cores(&["genesis_plus_gx"]);
    let file = rom(&h, &["A.chd"]);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"not a disc").unwrap();
    let one = plain(&h, "megacd", &["A.chd"], "A");
    only(&mut h, one.clone());
    let gpgx = CoreId::new("genesis_plus_gx").unwrap();
    assert_eq!(h.ui.game_core(&one), Some((gpgx, true)));
    h.ui.config.library.cd32x = vec!["a.chd".to_owned()];
    let picodrive = CoreId::new("picodrive").unwrap();
    assert_eq!(h.ui.game_core(&one), Some((picodrive, false)));
    assert_eq!(Some(launched(&mut h)), h.ui.game_core(&one));
}

#[test]
fn the_language_changes_all_the_texts_of_the_open_window() {
    let mut h = harness(false);
    h.ui.container = false;
    h.ui.open_infos();
    let words = [
        ["Infos", "Info"],
        ["Système :", "System:"],
        ["Core utilisé :", "Core used:"],
        ["Reconnu :", "Recognized:"],
        ["Région :", "Region:"],
        ["Copier", "Copy"],
        ["Ouvrir le dossier", "Open the folder"],
        ["Fermer", "Close"],
    ];
    for (i, l) in Lang::ALL.into_iter().enumerate() {
        let ctx = h.ctx.clone();
        h.ui.set_language(l, &ctx);
        settled(&mut h);
        let (texts, _) = frame(&mut h, Vec::new());
        // The window is drawn last.
        let title = texts.rfind(&format!("{}\n", words[0][i])).expect("title");
        let window = &texts[title..];
        for word in words {
            assert!(window.contains(word[i]), "{l:?}: {} in {window}", word[i]);
        }
        for word in &words[1..] {
            assert!(!window.contains(word[1 - i]), "{l:?}: {}", word[1 - i]);
        }
    }
}

#[test]
fn the_folder_of_the_game_opens_but_not_in_a_container() {
    let open = "Ouvrir le dossier";
    for is_dir in [false, true] {
        let mut h = harness(false);
        let mut one = plain(&h, "dos", &["dos", "Dune"], "Dune");
        one.is_dir = is_dir;
        let folder = if is_dir {
            one.path.clone()
        } else {
            rom(&h, &["dos"])
        };
        only(&mut h, one);
        h.ui.container = true;
        h.ui.open_infos();
        assert!(shows(&mut h, "Fermer"));
        assert!(!shows(&mut h, open), "nothing to open it here");
        h.ui.dialog = None;

        h.ui.container = false;
        h.ui.open_infos();
        h.focus(open, &[Key::ArrowLeft]);
        // The opener is not called by a test: the path is shown instead.
        h.ui.container = true;
        h.key(Key::Enter);
        match &h.ui.dialog {
            Some(Dialog::FolderPath { path, .. }) => assert_eq!(*path, folder),
            _ => panic!("the folder"),
        }
    }
}

#[test]
fn a_long_list_of_files_scrolls_with_the_arrows() {
    let mut h = harness(false);
    let mut one = plain(&h, "megacd", &["cd", "G.m3u"], "G");
    one.media = (10..60)
        .map(|n| rom(&h, &["cd", &format!("G{n}.cue")]))
        .collect();
    only(&mut h, one);
    h.ui.open_infos();
    let last = format!("- {}", joined(&["cd", "G59.cue"]).display());
    assert!(!shows(&mut h, &last));
    assert!(shows(&mut h, "Fermer"), "in the window");
    for by in DEVICES {
        hold(&mut h, by, NavKey::Down, 60);
        for _ in 0..60 {
            h.frame(Vec::new());
        }
        assert!(shows(&mut h, &last), "{by:?}");
        assert_eq!(focused(&mut h), "Fermer");
        hold(&mut h, by, NavKey::Up, 60);
        for _ in 0..60 {
            h.frame(Vec::new());
        }
        assert!(!shows(&mut h, &last), "{by:?}");
    }
}

#[test]
fn the_key_and_the_buttons_open_it() {
    for by in DEVICES {
        let mut h = harness(false);
        settled(&mut h);
        press(&mut h, by, NavKey::Right);
        let title = h.selected_title();
        let opened = |h: &mut Harness, how: &str| {
            assert!(
                matches!(h.ui.dialog, Some(Dialog::Infos(_))),
                "{by:?} {how}"
            );
            assert_eq!(value(&lines(h, Lang::Fr), "Titre : "), title);
            assert_eq!(focused(h), "Fermer", "{by:?} {how}");
            press(h, by, NavKey::Back);
            assert!(h.ui.dialog.is_none());
            assert_eq!(focused(h), GRID);
            assert_eq!(h.selected_title(), title);
        };
        press(&mut h, by, NavKey::Info);
        opened(&mut h, "key");
        // Also with the focus elsewhere.
        press(&mut h, by, NavKey::Up);
        press(&mut h, by, NavKey::Info);
        opened(&mut h, "key from the bar");
        open_card_menu(&mut h);
        press(&mut h, by, NavKey::Activate);
        opened(&mut h, "menu");
        click_text(&mut h, INFOS.get(Lang::Fr));
        opened(&mut h, "click");
        while focused(&mut h) == GRID {
            press(&mut h, by, NavKey::Down);
        }
        press(&mut h, by, NavKey::Right);
        assert_eq!(focused(&mut h), INFOS.get(Lang::Fr), "{by:?}");
        // The selection went down with the arrows.
        let title = h.selected_title();
        press(&mut h, by, NavKey::Activate);
        assert_eq!(value(&lines(&h, Lang::Fr), "Titre : "), title);
    }
}

#[test]
fn a_held_key_opens_it_once() {
    // I, then Enter on the button: the repeats of Enter neither close the window nor start the game.
    for nav in [NavKey::Info, NavKey::Activate] {
        let mut h = harness(false);
        settled(&mut h);
        if nav == NavKey::Activate {
            h.key(Key::End);
            press(&mut h, By::Keyboard, NavKey::Down);
            press(&mut h, By::Keyboard, NavKey::Right);
        }
        hold(&mut h, By::Keyboard, nav, 5);
        assert!(matches!(h.ui.dialog, Some(Dialog::Infos(_))), "{nav:?}");
    }
    // Closed while the key is held: not opened again.
    let mut h = harness(false);
    settled(&mut h);
    let down = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    h.frame(vec![down(Key::I)]);
    h.key(Key::Escape);
    h.frame(vec![down(Key::I)]);
    assert!(h.ui.dialog.is_none());
}

#[test]
fn the_key_does_nothing_in_the_search_under_a_window_a_menu_or_while_learning() {
    let i = |pressed| Event::Key {
        key: Key::I,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let mut h = harness(false);
    h.frame(Vec::new());
    h.key(Key::Slash);
    h.frame(vec![i(true), Event::Text("i".to_owned())]);
    h.frame(vec![i(false)]);
    assert_eq!(h.ui.filter.search, "i");
    assert!(h.ui.dialog.is_none());

    for by in DEVICES {
        let mut h = harness(false);
        settled(&mut h);
        h.ui.open_dialog(Dialog::Notice(Message::same("a window")));
        press(&mut h, by, NavKey::Info);
        assert!(matches!(h.ui.dialog, Some(Dialog::Notice(_))), "{by:?}");

        let mut h = harness(false);
        open_computers(&mut h, by);
        press(&mut h, by, NavKey::Info);
        assert!(h.ui.dialog.is_none(), "{by:?}: bar");

        let mut h = harness(false);
        open_card_menu(&mut h);
        press(&mut h, by, NavKey::Info);
        assert!(h.ui.dialog.is_none(), "{by:?}: card");

        let mut h = harness(false);
        let pad = unknown_pad();
        h.ui.set_learnable_pads(vec![super::pad_settings::LearnPad {
            id: pad.id,
            guid: pad.guid,
            name: pad.name,
        }]);
        assert!(h.ui.open_pad_learning(crate::gamepad::PadId(7)));
        h.ui.set_page(Page::Home);
        settled(&mut h);
        press(&mut h, by, NavKey::Info);
        assert!(h.ui.dialog.is_none(), "{by:?}: learning");
    }
}

#[test]
fn the_first_line_of_the_pane_holds_at_1280_px() {
    for l in Lang::ALL {
        let mut h = harness(false);
        h.ui.config.ui.language = Some(l);
        let texts = settled(&mut h);
        let place = |label: &str| {
            let mut places = texts.iter().filter(|(t, _)| t == label);
            let place = places.next().unwrap_or_else(|| panic!("{label}")).1;
            assert!(places.next().is_none(), "{label} once");
            place
        };
        let fold = place(crate::library::home_text::PANE_FOLD.get(l));
        let infos = place(INFOS.get(l));
        assert!((fold.center().y - infos.center().y).abs() < 4.0);
        assert!(infos.left() > fold.right() && infos.right() < 1272.0);
        // Folded: the line is for what is running and for the signal.
        h.key(Key::V);
        assert!(!shows(&mut h, INFOS.get(l)));
    }
}

#[test]
fn the_button_is_off_without_a_game() {
    let mut h = harness(false);
    h.ui.games.clear();
    h.ui.refilter(None);
    click_text(&mut h, INFOS.get(Lang::Fr));
    assert!(h.ui.dialog.is_none());
    h.ui.focus = Some(Focus::Pane);
    press(&mut h, By::Pad, NavKey::Right);
    assert_ne!(focused(&mut h), INFOS.get(Lang::Fr));
}

#[test]
fn a_title_is_shown_on_one_line() {
    let mut h = harness(false);
    let one = plain(&h, "snes", &["a.sfc"], "Du\nne\u{202e}");
    let shown = lines_of(&mut h, one, Lang::Fr);
    assert_eq!(shown[0], "Titre : Du ne");
}

/// The windows of the library, closed by Enter (their first button) and by Escape.
const WINDOWS: [fn(&mut Harness); 3] = [
    |h| h.ui.open_infos(),
    |h| h.ui.open_dialog(Dialog::Notice(Message::same("a window"))),
    |h| h.ui.open_dialog(Dialog::Unclassified(Vec::new())),
];

#[test]
fn a_key_held_when_a_window_closes_does_nothing_more() {
    for open in WINDOWS {
        for nav in [NavKey::Activate, NavKey::Back] {
            let mut h = harness(false);
            h.ui.filter.search = "Fict".to_owned();
            h.ui.refilter(None);
            settled(&mut h);
            open(&mut h);
            settled(&mut h);
            hold(&mut h, By::Keyboard, nav, 5);
            assert!(h.ui.dialog.is_none(), "{nav:?}: closed, nothing launched");
            assert_eq!(h.ui.filter.search, "Fict", "{nav:?}");
            assert_eq!(focused(&mut h), GRID, "{nav:?}");
            // A new press does its work.
            press(&mut h, By::Keyboard, nav);
            if nav == NavKey::Activate {
                assert!(h.ui.dialog.is_some(), "no core for the game");
            } else {
                assert_eq!(h.ui.filter.search, "");
            }
        }
    }
}

#[test]
fn escape_held_goes_back_one_step() {
    let mut h = harness(false);
    h.ui.open_settings(SettingsTab::Games);
    settled(&mut h);
    h.ui.open_dialog(Dialog::Notice(Message::same("a window")));
    settled(&mut h);
    hold(&mut h, By::Keyboard, NavKey::Back, 5);
    assert!(h.ui.dialog.is_none());
    assert_eq!(h.ui.page, Page::Settings);
    // egui takes the focus away at each repeat: the page keeps it.
    press(&mut h, By::Keyboard, NavKey::Back);
    hold(&mut h, By::Keyboard, NavKey::Back, 5);
    assert_eq!(h.ui.page, Page::Home);
    assert_eq!(focused(&mut h), GRID);
}

/// The same messages serve for the folder of a game, of the ROMs or of the definitions of systems.
#[test]
fn the_messages_of_an_opened_folder_are_true_for_any_folder() {
    let messages = [
        [
            "Dossier ouvert dans le gestionnaire de fichiers.",
            "Folder opened in the file manager.",
        ],
        ["Dossier", "Folder"],
    ];
    for (i, l) in Lang::ALL.into_iter().enumerate() {
        let mut h = harness(false);
        h.ui.config.ui.language = Some(l);
        let path = rom(&h, &["dos", "Dune"]);
        let host_hint = None;
        for (outcome, [fr, en]) in [
            crate::platform::FolderOutcome::Opened,
            crate::platform::FolderOutcome::ShowPath { path, host_hint },
        ]
        .into_iter()
        .zip(messages)
        {
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(outcome).unwrap();
            h.ui.folder_task = Some(rx);
            let texts = settled(&mut h);
            let expected = [fr, en][i];
            assert!(texts.iter().any(|(t, _)| t == expected), "{expected}");
        }
        assert!(matches!(h.ui.dialog, Some(Dialog::FolderPath { .. })));
    }
}

/// A game waits for its core, and the player reads `window` of another game when the install ends.
fn install_ends_under(window: fn(&mut Harness), ok: bool) -> (Harness, GameId) {
    let mut h = harness(false);
    settled(&mut h);
    let game = h.ui.selected_game().unwrap().id;
    let core = CoreId::new("other").unwrap();
    h.ui.awaiting_core = Some((core.clone(), game));
    h.key(Key::ArrowRight);
    window(&mut h);
    settled(&mut h);
    h.ui.cores.push_completed(core, ok);
    settled(&mut h);
    (h, game)
}

/// Here no core is installed: a launch asks to install one.
fn asked_for(h: &Harness) -> Option<GameId> {
    match &h.ui.dialog {
        Some(Dialog::Install { game_id, .. }) => Some(*game_id),
        _ => None,
    }
}

#[test]
fn a_game_whose_core_is_ready_starts_when_the_window_closes() {
    for nav in [NavKey::Back, NavKey::Activate] {
        for by in DEVICES {
            let (mut h, game) = install_ends_under(|h| h.ui.open_infos(), true);
            assert!(matches!(h.ui.dialog, Some(Dialog::Infos(_))), "still read");
            press(&mut h, by, nav);
            h.frame(Vec::new());
            assert_eq!(asked_for(&h), Some(game), "{by:?} {nav:?}");
            // Once.
            h.ui.dialog = None;
            settled(&mut h);
            assert!(h.ui.dialog.is_none());
        }
    }
}

#[test]
fn nothing_starts_after_the_window_when_the_wait_is_over() {
    // The install failed.
    let (mut h, _) = install_ends_under(|h| h.ui.open_infos(), false);
    press(&mut h, By::Pad, NavKey::Back);
    settled(&mut h);
    assert!(h.ui.dialog.is_none());
    assert!(h.ui.awaiting_core.is_none());

    // Another game was started.
    let (mut h, _) = install_ends_under(|h| h.ui.open_infos(), true);
    let other = h.ui.selected_game().unwrap().clone();
    h.ui.game_started(&LaunchRequest {
        game: Some(other.id),
        title: other.title,
        core: CoreId::new("gambatte").unwrap(),
        core_path: PathBuf::from("core"),
        content: GameContent::Files(vec![other.path]),
        computer: false,
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    });
    press(&mut h, By::Pad, NavKey::Back);
    settled(&mut h);
    assert!(h.ui.dialog.is_none());

    // Under any other window, the game is forgotten, as before.
    let notice = |h: &mut Harness| h.ui.open_dialog(Dialog::Notice(Message::same("a window")));
    let (mut h, _) = install_ends_under(notice, true);
    assert!(h.ui.awaiting_core.is_none());
    press(&mut h, By::Pad, NavKey::Back);
    settled(&mut h);
    assert!(h.ui.dialog.is_none());
}
