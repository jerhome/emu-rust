//! Which core plays an arcade game, on the screen and at the launch (design v8.5 section 7). The arcade machine is
//! published for the whole process: each test runs itself again in a child process.

use super::arcade_add::asked_for_covers;
use super::arcade_launch::{READS_ZIP, Room, one_launch, room, zip};
use super::home_screen::focused;
use super::*;
use crate::library::custom_launch::Pick;

const FBNEO: &str = "fbneo";
const MAME: &str = "mame2003_plus";
const PROGRAM: &[u8] = b"program";
const BIOS: &[u8] = b"bios";

fn in_child(test: &str) -> bool {
    super::in_child(module_path!(), test, &[("MOCK_EXTENSIONS", "zip|7z")])
}

/// A game of a list: its attributes, its title, its files.
type Listed<'a> = (&'a str, &'a str, &'a [(&'a str, &'a [u8])]);

impl Room {
    /// The list of `core`, as if it was downloaded.
    fn list(&self, core: &str, games: &[Listed<'_>]) {
        let mut xml = String::from("<?xml version=\"1.0\"?>\n<datafile>\n");
        for (attributes, title, files) in games {
            xml += &format!("<game {attributes}><description>{title}</description>\n");
            for (name, bytes) in *files {
                if name.ends_with(".chd") {
                    xml += &format!("<disk name=\"{name}\"/>\n");
                    continue;
                }
                let (size, crc) = (bytes.len(), crc32fast::hash(bytes));
                xml += &format!("<rom name=\"{name}\" size=\"{size}\" crc=\"{crc:08x}\"/>\n");
            }
            xml += "</game>\n";
        }
        xml += "</datafile>\n";
        std::fs::create_dir_all(self.dirs.arcade_lists()).unwrap();
        std::fs::write(self.dirs.arcade_lists().join(format!("{core}.xml")), xml).unwrap();
    }

    /// The scan of the interface, which compares the archives with the lists.
    fn check(&mut self) {
        let options = ScanOptions {
            roots: vec![self.dirs.root.join("roms")],
            arcade_lists: Some(self.dirs.arcade_lists()),
            system_dir: Some(self.dirs.system.clone()),
            ..ScanOptions::default()
        };
        let db = self.h.ui.db.as_mut().unwrap();
        db.scan(&options, &AtomicBool::new(false), &mut |_| {})
            .unwrap();
        self.h.ui.reload_games();
    }

    fn game(&self, archive: &Path) -> &Game {
        self.h.ui.games.iter().find(|g| g.path == archive).unwrap()
    }

    fn keep(&mut self, archive: &Path, core: Option<&str>) {
        let id = self.game(archive).id;
        let db = self.h.ui.db.as_mut().unwrap();
        db.set_arcade_core(id, core).unwrap();
        self.h.ui.reload_games();
    }

    /// The titles of the arcade games, in the order of the grid.
    fn titles(&mut self) -> Vec<String> {
        self.h.ui.filter.system = Some("arcade".into());
        self.h.ui.refilter(None);
        let ui = &self.h.ui;
        let titles = ui.visible.iter().map(|&i| ui.games[i].title.clone());
        titles.collect()
    }

    fn core_of(&self, archive: &Path) -> (String, bool) {
        let (core, installed) = self.h.ui.game_core(self.game(archive)).unwrap();
        (core.to_string(), installed)
    }
}

/// « tanks », complete for both cores under two titles, and « zebra », which only MAME calls complete.
fn two_games(r: &Room) -> (PathBuf, PathBuf) {
    r.list(
        FBNEO,
        &[
            ("name=\"tanks\"", "Tanks", &[("t1", PROGRAM)]),
            ("name=\"zebra\"", "Zebra", &[("z2", b"newer")]),
        ],
    );
    r.list(
        MAME,
        &[
            ("name=\"tanks\"", "Battle Tanks", &[("t1", PROGRAM)]),
            ("name=\"zebra\"", "A Zebra", &[("z1", b"older")]),
        ],
    );
    let tanks = r.put("", "tanks.zip", &zip(&[("t1", PROGRAM)]));
    let zebra = r.put("", "zebra.zip", &zip(&[("z1", b"older")]));
    (tanks, zebra)
}

#[test]
fn the_core_that_has_everything_plays_and_names_the_game() {
    if !in_child("the_core_that_has_everything_plays_and_names_the_game") {
        return;
    }
    let mut r = room(&[FBNEO, MAME]);
    r.install(FBNEO, READS_ZIP);
    r.install(MAME, READS_ZIP);
    let (tanks, zebra) = two_games(&r);
    r.check();
    assert_eq!(r.titles(), ["A Zebra", "Tanks"]);
    assert_eq!(r.core_of(&tanks), (FBNEO.to_owned(), true));
    assert_eq!(r.core_of(&zebra), (MAME.to_owned(), true));
    let request = r.play(&tanks).expect("launched");
    assert_eq!((request.core.as_str(), &*request.title), (FBNEO, "Tanks"));
    let request = r.play(&zebra).expect("launched");
    assert_eq!((request.core.as_str(), &*request.title), (MAME, "A Zebra"));

    // « Core utilisé » of the cores screen decides between two complete cores, at once.
    r.h.ui.prefer_core("arcade", CoreId::new(MAME).unwrap());
    assert_eq!(r.titles(), ["A Zebra", "Battle Tanks"]);
    assert_eq!(r.play(&tanks).expect("launched").core.as_str(), MAME);
}

#[test]
fn a_kept_core_plays_until_the_choice_is_automatic_again() {
    if !in_child("a_kept_core_plays_until_the_choice_is_automatic_again") {
        return;
    }
    let mut r = room(&[FBNEO, MAME]);
    r.install(FBNEO, READS_ZIP);
    let (tanks, _) = two_games(&r);
    r.check();
    r.keep(&tanks, Some(MAME));
    // Not installed either, but it alone has all of « zebra ».
    assert_eq!(r.titles(), ["A Zebra", "Battle Tanks"]);
    assert_eq!(r.core_of(&tanks), (MAME.to_owned(), false));
    assert!(r.play(&tanks).is_none());
    assert_eq!(offered(&r), (MAME.to_owned(), Some(FBNEO.to_owned())));
    r.install(MAME, READS_ZIP);
    assert_eq!(r.play(&tanks).expect("launched").core.as_str(), MAME);
    r.keep(&tanks, None);
    let request = r.play(&tanks).expect("launched");
    assert_eq!((request.core.as_str(), &*request.title), (FBNEO, "Tanks"));
    // Out of the machine, a kept core does not count any more.
    r.keep(&tanks, Some("acme_arcade"));
    assert_eq!(r.core_of(&tanks), (FBNEO.to_owned(), true));
}

/// What the cover worker asks for « tanks » and « zebra », in this order.
fn covers(r: &mut Room, preferred: Option<&str>) -> Vec<(String, String)> {
    let db = r.h.ui.db.as_mut().unwrap();
    db.clear_missing_covers().unwrap();
    let asked = asked_for_covers(&r.h, preferred).into_iter();
    let mut asked: Vec<_> = asked
        .filter(|q| q.title_screen)
        .map(|q| (q.file_name, q.database, q.title))
        .collect();
    asked.sort();
    asked.into_iter().map(|(_, d, t)| (d, t)).collect()
}

#[test]
fn the_cover_is_that_of_the_core_that_plays() {
    if !in_child("the_cover_is_that_of_the_core_that_plays") {
        return;
    }
    let mut r = room(&[FBNEO, MAME]);
    let (tanks, zebra) = two_games(&r);
    r.install(FBNEO, READS_ZIP);
    r.install(MAME, READS_ZIP);
    r.check();
    let fbneo = |title: &str| ("FBNeo - Arcade Games".to_owned(), title.to_owned());
    let mame = |title: &str| ("MAME".to_owned(), title.to_owned());
    assert_eq!(covers(&mut r, None), [fbneo("Tanks"), mame("A Zebra")]);
    assert_eq!(
        covers(&mut r, Some(MAME)),
        [mame("Battle Tanks"), mame("A Zebra")]
    );
    let asked = Told::default();
    r.h.ui.covers = Box::new(asked.clone());
    r.h.ui.prefer_core("arcade", CoreId::new(MAME).unwrap());
    let told = asked.0.borrow().last().cloned().flatten();
    assert_eq!(told.as_deref(), Some(MAME), "the worker follows the screen");
    r.keep(&tanks, Some(MAME));
    r.keep(&zebra, Some(FBNEO));
    assert_eq!(covers(&mut r, None), [mame("Battle Tanks"), fbneo("Zebra")]);
}

/// The « Core utilisé » of the arcade machine given to the covers, each time.
#[derive(Clone, Default)]
struct Told(std::rc::Rc<std::cell::RefCell<Vec<Option<String>>>>);

impl CoverProvider for Told {
    fn poll(&mut self, _: &egui::Context) {}
    fn texture(&mut self, _: &egui::Context, _: &Game) -> Option<egui::TextureHandle> {
        None
    }
    fn visible(&mut self, _: &[GameId]) {}
    fn status(&self) -> Option<Message> {
        None
    }
    fn configure(&mut self, config: &Config) {
        let core = config.cores.preferred.get("arcade").cloned();
        self.0.borrow_mut().push(core);
    }
}

/// Five games of the list of FinalBurn Neo, the first whole; the others lack something. The BIOS is not there.
fn five_games(r: &Room) -> [PathBuf; 5] {
    let games: &[Listed<'_>] = &[
        ("isbios=\"yes\" name=\"board\"", "Board", &[("b1", BIOS)]),
        ("name=\"whole\"", "Whole", &[("w1", PROGRAM)]),
        (
            "name=\"slug\" romof=\"board\"",
            "Slug",
            &[("s1", PROGRAM), ("b1", BIOS)],
        ),
        ("name=\"tanks\"", "Tanks", &[("t1", b"parent")]),
        (
            "name=\"tanksj\" romof=\"tanks\"",
            "Tanks (Japan)",
            &[("j1", PROGRAM), ("t1", b"parent")],
        ),
        (
            "name=\"zebra\"",
            "Zebra",
            &[("z1", b"new"), ("z2", b"newer")],
        ),
        (
            "name=\"drive\"",
            "Drive",
            &[("d1", PROGRAM), ("d.chd", b"")],
        ),
    ];
    r.list(FBNEO, games);
    r.list(MAME, &[]);
    [
        r.put("", "whole.zip", &zip(&[("w1", PROGRAM)])),
        r.put("", "slug.zip", &zip(&[("s1", PROGRAM)])),
        r.put("", "tanksj.zip", &zip(&[("j1", PROGRAM)])),
        r.put("", "zebra.zip", &zip(&[("z1", b"old"), ("z2", b"older")])),
        r.put("", "drive.zip", &zip(&[("d1", PROGRAM)])),
    ]
}

const MARKS: [(&str, &str); 4] = [
    ("BIOS absent", "missing BIOS"),
    ("jeu parent absent", "missing parent game"),
    ("autre version", "other version"),
    ("non pris en charge", "not supported"),
];

/// How many cards of the arcade games have each mark.
fn marks(r: &mut Room, lang: Lang) -> [usize; 4] {
    r.h.ui.dialog = None;
    r.h.ui.config.ui.language = Some(lang);
    r.h.ui.filter.system = Some("arcade".into());
    r.h.ui.refilter(None);
    r.h.texts(Vec::new());
    let texts = r.h.texts(Vec::new());
    MARKS.map(|(fr, en)| {
        let mark = if lang == Lang::Fr { fr } else { en };
        texts.iter().filter(|(t, _)| t == mark).count()
    })
}

#[test]
fn a_card_says_what_the_core_that_plays_does_not_find() {
    if !in_child("a_card_says_what_the_core_that_plays_does_not_find") {
        return;
    }
    let mut r = room(&[FBNEO, MAME, "acme_arcade"]);
    r.install(FBNEO, READS_ZIP);
    let [_, slug, ..] = five_games(&r);
    r.scan();
    assert_eq!(marks(&mut r, Lang::Fr), [0; 4], "nothing compared yet");
    r.check();
    assert_eq!(marks(&mut r, Lang::Fr), [1; 4]);
    assert_eq!(marks(&mut r, Lang::En), [1; 4]);
    // The mark is that of the core used: this one has no list.
    r.install("acme_arcade", READS_ZIP);
    r.keep(&slug, Some("acme_arcade"));
    assert_eq!(marks(&mut r, Lang::Fr), [0, 1, 1, 1]);
    r.keep(&slug, None);
    r.put("", "board.zip", &zip(&[("b1", BIOS)]));
    r.check();
    assert_eq!(marks(&mut r, Lang::Fr), [0, 1, 1, 1]);
}

/// The text of the open dialog, in both languages.
fn dialog(r: &mut Room) -> (String, String) {
    r.h.ui.config.ui.language = Some(Lang::En);
    let en = r.h.read();
    r.h.ui.config.ui.language = Some(Lang::Fr);
    (r.h.read(), en)
}

fn answer(r: &mut Room, pick: Pick) -> Option<LaunchRequest> {
    let ctx = r.h.ctx.clone();
    r.h.ui.resolve_custom(pick, &ctx);
    one_launch(r.h.frame(Vec::new()))
}

#[test]
fn an_incomplete_game_says_what_is_missing_before_it_starts() {
    if !in_child("an_incomplete_game_says_what_is_missing_before_it_starts") {
        return;
    }
    let mut r = room(&[FBNEO]);
    r.install(FBNEO, READS_ZIP);
    let [whole, slug, tanksj, zebra, drive] = five_games(&r);
    r.check();
    assert!(r.play(&whole).is_some());
    for (game, says_fr, says_en) in [
        (
            &slug,
            "a besoin d'un BIOS, absent ou incomplet pour fbneo : board.zip. Copiez-le",
            "needs a BIOS, which is missing or incomplete for fbneo: board.zip. Copy it",
        ),
        (&tanksj, "tanks.zip", "tanks.zip"),
        (
            &zebra,
            "sont absents ou diffèrent de ceux que fbneo attend : z1, z2. Le jeu peut quand même marcher.",
            "are missing or differ from those fbneo expects: z1, z2. The game may still work.",
        ),
        (&drive, "CHD", "CHD"),
    ] {
        assert!(r.play(game).is_none());
        let (fr, en) = dialog(&mut r);
        assert!(fr.contains(says_fr), "{fr}");
        assert!(en.contains(says_en), "{en}");
        assert!(fr.contains("Lancer quand même") && en.contains("Launch anyway"));
        assert_eq!(focused(&mut r.h), "Annuler");
        assert!(answer(&mut r, Pick::Cancel).is_none());
        assert!(r.h.ui.dialog.is_none());
        assert!(r.play(game).is_none());
        let request = answer(&mut r, Pick::Primary).expect("launched");
        assert_eq!(request.spec, Some(ContentSpec::File(game.clone())));
    }
    // Then only, the questions of any core that nobody tried.
    r.h.ui.config.custom_systems.works_for_me.clear();
    assert!(r.play(&slug).is_none());
    assert!(answer(&mut r, Pick::Primary).is_none());
    let untested = matches!(
        r.h.ui.dialog,
        Some(Dialog::Custom(CustomDialog::Untested { .. }))
    );
    assert!(untested);
}

/// C on the game of `archive`.
fn launch_with(r: &mut Room, archive: &Path) -> String {
    r.h.ui.dialog = None;
    r.h.ui.game_over(None, None);
    let id = r.game(archive).id;
    r.h.ui.refilter(Some(id));
    r.h.ui.focus = Some(Focus::Grid);
    r.h.frame(Vec::new());
    r.h.key(Key::C);
    r.h.read()
}

/// Goes to `label` with Tab, then Enter.
fn press(r: &mut Room, label: &str) -> Option<LaunchRequest> {
    r.h.focus(label, &[Key::Tab]);
    let launched = one_launch(r.h.key(Key::Enter));
    r.h.frame(Vec::new());
    launched
}

#[test]
fn launch_with_shows_the_cores_and_keeps_one_if_asked() {
    if !in_child("launch_with_shows_the_cores_and_keeps_one_if_asked") {
        return;
    }
    let mut r = room(&[FBNEO, MAME, "acme_arcade"]);
    r.h.ui.config.cores.buildbot_url = Some("http://127.0.0.1:9".into());
    r.install(FBNEO, READS_ZIP);
    r.install(MAME, READS_ZIP);
    let (tanks, zebra) = two_games(&r);
    r.check();
    let (complete, other) = ("tous les fichiers", "autre version");
    let shown = launch_with(&mut r, &zebra);
    for line in [
        format!("{FBNEO} : {other}"),
        format!("{MAME} : {complete}"),
        "acme_arcade : à installer".to_owned(),
        format!("Choix automatique : {MAME}"),
        "Retenir pour ce jeu".to_owned(),
    ] {
        assert!(shown.contains(&line), "{line} in {shown}");
    }
    assert!(shown.contains("sauvegardes"), "{shown}");
    r.h.key(Key::Escape);
    assert!(r.h.ui.dialog.is_none());

    // Once.
    launch_with(&mut r, &tanks);
    let mame = format!("{MAME} : {complete}");
    let request = press(&mut r, &mame).expect("launched");
    let shown = (request.core.as_str(), &*request.title);
    assert_eq!(shown, (MAME, "Battle Tanks"));
    assert_eq!(r.titles(), ["A Zebra", "Tanks"]);
    assert_eq!(r.play(&tanks).expect("launched").core.as_str(), FBNEO);
    // Every time.
    launch_with(&mut r, &tanks);
    assert!(press(&mut r, "Retenir pour ce jeu").is_none());
    assert_eq!(press(&mut r, &mame).expect("launched").core.as_str(), MAME);
    assert_eq!(r.titles(), ["A Zebra", "Battle Tanks"]);
    assert_eq!(r.play(&tanks).expect("launched").core.as_str(), MAME);
    let shown = launch_with(&mut r, &tanks);
    assert!(shown.contains(&format!("{mame}, retenu")), "{shown}");
    let automatic = format!("Choix automatique : {FBNEO}");
    let request = press(&mut r, &automatic).expect("launched");
    assert_eq!(request.core.as_str(), FBNEO);
    assert_eq!(r.play(&tanks).expect("launched").core.as_str(), FBNEO);

    // The core asked for has its own mark, and may have to be installed.
    launch_with(&mut r, &zebra);
    assert!(press(&mut r, &format!("{FBNEO} : {other}")).is_none());
    let incomplete = matches!(
        r.h.ui.dialog,
        Some(Dialog::Custom(CustomDialog::ArcadeFiles { .. }))
    );
    assert!(incomplete);
    let (fr, en) = dialog(&mut r);
    assert!(
        fr.contains("« Zebra »") && en.contains("\"Zebra\""),
        "{fr} {en}"
    );
    launch_with(&mut r, &zebra);
    assert!(press(&mut r, "acme_arcade : à installer").is_none());
    assert!(r.h.read().contains("acme_arcade n'est pas installé"));
    // This core plays at the end of its installation, though it is not kept.
    assert!(answer(&mut r, Pick::Primary).is_none());
    let acme = CoreId::new("acme_arcade").unwrap();
    r.put_core("acme_arcade");
    r.h.ui.cores.push_completed(acme.clone(), true);
    let request = one_launch(r.h.frame(Vec::new())).expect("launched");
    assert_eq!(request.core, acme);
    assert_eq!(r.core_of(&zebra).0, MAME);
}

#[test]
fn only_the_card_of_an_arcade_game_offers_its_cores() {
    if !in_child("only_the_card_of_an_arcade_game_offers_its_cores") {
        return;
    }
    let mut r = room(&[FBNEO]);
    let (tanks, _) = two_games(&r);
    let folder = r.dirs.root.join("roms").join("gb");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plain.gb"), b"another machine").unwrap();
    r.check();
    let id = r.game(&tanks).id;
    r.h.ui.refilter(Some(id));
    super::home_screen::open_card_menu(&mut r.h);
    assert!(r.h.read().contains("Lancer avec…"));
    r.h.key(Key::Escape);
    let other = r.h.ui.games.iter().find(|g| g.system != "arcade").unwrap();
    let other = other.path.clone();
    launch_with(&mut r, &other);
    assert!(r.h.ui.dialog.is_none());
    super::home_screen::open_card_menu(&mut r.h);
    assert!(!r.h.read().contains("Lancer avec…"));
}

/// The core offered for a game that no core can start whole, and the other one.
fn offered(r: &Room) -> (String, Option<String>) {
    let Some(Dialog::Custom(CustomDialog::ArcadeCore { core, other, .. })) = &r.h.ui.dialog else {
        panic!("a core is offered");
    };
    (
        core.to_string(),
        other.as_ref().map(|(core, _)| core.to_string()),
    )
}

#[test]
fn the_core_that_has_everything_is_offered_for_installation() {
    if !in_child("the_core_that_has_everything_is_offered_for_installation") {
        return;
    }
    let mut r = room(&[FBNEO, MAME]);
    r.h.ui.config.cores.buildbot_url = Some("http://127.0.0.1:9".into());
    r.install(FBNEO, READS_ZIP);
    let (_, zebra) = two_games(&r);
    r.check();
    let both = (MAME.to_owned(), Some(FBNEO.to_owned()));
    assert!(r.play(&zebra).is_none());
    assert_eq!(offered(&r), both);
    let (fr, en) = dialog(&mut r);
    assert!(fr.contains("Lancer avec fbneo"), "{fr}");
    assert!(en.contains("Launch with fbneo"), "{en}");
    assert!(answer(&mut r, Pick::Secondary).is_none());
    let request = answer(&mut r, Pick::Primary).expect("the files are not those of this core");
    assert_eq!((request.core.as_str(), &*request.title), (FBNEO, "Zebra"));

    assert!(r.play(&zebra).is_none());
    assert!(answer(&mut r, Pick::Primary).is_none());
    let id = r.game(&zebra).id;
    let mame = CoreId::new(MAME).unwrap();
    assert_eq!(r.h.ui.awaiting_core, Some((mame.clone(), id)));
    r.put_core(MAME);
    r.h.ui.cores.push_completed(mame, true);
    let request = one_launch(r.h.frame(Vec::new())).expect("launched");
    assert_eq!(request.core.as_str(), MAME);
}

#[test]
fn a_core_installed_for_no_game_counts_at_once() {
    if !in_child("a_core_installed_for_no_game_counts_at_once") {
        return;
    }
    let mut r = room(&[FBNEO, MAME]);
    r.install(FBNEO, READS_ZIP);
    let (tanks, _) = two_games(&r);
    r.check();
    r.h.ui.prefer_core("arcade", CoreId::new(MAME).unwrap());
    assert_eq!(r.titles(), ["A Zebra", "Tanks"]);
    r.put_core(MAME);
    let mame = CoreId::new(MAME).unwrap();
    r.h.ui.cores.push_completed(mame, true);
    assert!(one_launch(r.h.frame(Vec::new())).is_none());
    assert_eq!(r.core_of(&tanks), (MAME.to_owned(), true));
    assert_eq!(r.titles(), ["A Zebra", "Battle Tanks"]);
}

fn defined_cores(r: &Room) -> Vec<String> {
    let load = emu_library::Catalog::load(&r.dirs.custom_systems);
    load.catalog.custom("arcade").unwrap().cores.clone()
}

#[test]
fn the_core_that_has_everything_joins_the_machine() {
    if !in_child("the_core_that_has_everything_joins_the_machine") {
        return;
    }
    let mut r = room(&[FBNEO]);
    r.h.ui.config.cores.buildbot_url = Some("http://127.0.0.1:9".into());
    for core in [MAME, FBNEO] {
        let ready = &mut r.h.ui.config.custom_systems;
        ready.works_for_me.insert(format!("{core}@arcade"));
        ready.content_accepted.insert(core.into());
    }
    r.install(FBNEO, READS_ZIP);
    let (_, zebra) = two_games(&r);
    r.check();
    let both = (MAME.to_owned(), Some(FBNEO.to_owned()));
    for pick in [Pick::Cancel, Pick::Primary] {
        assert!(r.play(&zebra).is_none());
        assert_eq!(offered(&r), both);
        assert_eq!(defined_cores(&r), [FBNEO]);
        assert!(answer(&mut r, pick).is_none());
    }
    assert_eq!(defined_cores(&r), [FBNEO, MAME]);
    assert!(r.h.ui.awaiting_core.is_some());

    // Installed already: the game starts at once.
    let mut r = room(&[FBNEO]);
    for core in [MAME, FBNEO] {
        let ready = &mut r.h.ui.config.custom_systems;
        ready.works_for_me.insert(format!("{core}@arcade"));
        ready.content_accepted.insert(core.into());
    }
    r.install(FBNEO, READS_ZIP);
    r.install(MAME, READS_ZIP);
    let (_, zebra) = two_games(&r);
    r.check();
    assert!(r.play(&zebra).is_none());
    assert_eq!(offered(&r), both);
    let request = answer(&mut r, Pick::Primary).expect("launched");
    assert_eq!(request.core.as_str(), MAME);
    assert_eq!(defined_cores(&r), [FBNEO, MAME]);
    let ctx = r.h.ctx.clone();
    r.h.ui.publish_if_due(&ctx);
    assert_eq!(r.play(&zebra).expect("launched").core.as_str(), MAME);
}

/// A core without a list is an arcade one because the user says so; a core of the machine may also play cartridges.
#[cfg(unix)]
#[test]
fn the_command_line_reads_in_place_the_archives_of_the_cores_of_the_machine() {
    if !in_child("the_command_line_reads_in_place_the_archives_of_the_cores_of_the_machine") {
        return;
    }
    let mut r = room(&["acme_arcade", "gambatte"]);
    r.install("acme_arcade", READS_ZIP);
    r.install("gambatte", "supported_extensions = \"gb\"");
    let game = r.put("", "tanks.zip", &zip(&[("t1", PROGRAM)]));
    for (core, spec) in [
        ("acme_arcade", Some(ContentSpec::File(game.clone()))),
        ("gambatte", None),
        ("other_core", None),
    ] {
        let path = PathBuf::from(format!("{core}_libretro.so"));
        let mut options = super::e2e::options(&r.dirs, &path, &game);
        crate::prepare_archived_disc(&mut options, &mut |_| {}, &mut |_, _| {}).unwrap();
        assert_eq!(options.spec, spec, "{core}");
        let system = options.game_system.as_deref();
        assert_eq!(system, spec.is_some().then_some("arcade"));
    }
}

/// The `.info` of a core with a list names the BIOS of every board.
#[test]
fn the_banner_of_the_bios_files_ignores_the_info_of_a_core_with_a_list() {
    if !in_child("the_banner_of_the_bios_files_ignores_the_info_of_a_core_with_a_list") {
        return;
    }
    let info = format!(
        "{READS_ZIP}\nfirmware_count = 1\nfirmware0_desc = \"Board\"\n\
         firmware0_path = \"board.zip\"\nfirmware0_opt = \"false\""
    );
    let mut r = room(&[FBNEO, "acme_arcade"]);
    r.install(FBNEO, &info);
    r.install("acme_arcade", &info);
    let (tanks, _) = two_games(&r);
    r.check();
    let banner = |r: &mut Room| {
        let id = r.game(&tanks).id;
        r.h.ui.refilter(Some(id));
        r.h.ui.firmware_banner().map(|b| b.wanted)
    };
    assert_eq!(banner(&mut r), None);
    r.keep(&tanks, Some("acme_arcade"));
    assert_eq!(banner(&mut r).as_deref(), Some("board.zip"));
}
