//! Coins and free play of the arcade games (design v8.5 §12).

use std::collections::BTreeMap;
use std::path::Path;

use emu_assets::cores::{CoreId, CorePreferences};
use emu_library::{ARCADE_ID, ARCHIVE_EXTENSIONS, arcade_source};
use emu_runtime::{CoreOption, Emulator};
use winit::keyboard::KeyCode;

/// Start of the keys of the board settings fbneo declares for the game it loads.
const BOARD_SETTING: &str = "fbneo-dipswitch-";

/// The keys of player 1 that insert a coin and start the game (Select and Start).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoinKeys {
    pub coin: Vec<KeyCode>,
    pub start: Vec<KeyCode>,
}

fn pass_id() -> egui::Id {
    egui::Id::unique("arcade-pass")
}

/// Says that this pass draws over an arcade game (`None`: another game). Read by the keys screen and the help, which
/// the library shares: a mark of an earlier pass counts for nothing.
pub(crate) fn publish(ctx: &egui::Context, keys: Option<CoinKeys>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(pass_id(), (pass, keys)));
}

/// What [`publish`] said during this pass.
pub(crate) fn published(ctx: &egui::Context) -> Option<CoinKeys> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64, Option<CoinKeys>)>(pass_id()))
        .filter(|(at, _)| *at == pass)
        .and_then(|(_, keys)| keys)
}

/// Whether the game about to start is one of the arcade machine: an archive without libretro name (that machine has
/// none), played by one of its cores while it exists.
pub(crate) fn plays_arcade(
    prefs: &CorePreferences,
    core: &CoreId,
    game_system: Option<&str>,
    content: Option<&Path>,
) -> bool {
    let archive = content
        .and_then(Path::extension)
        .and_then(|e| e.to_str())
        .is_some_and(|e| ARCHIVE_EXTENSIONS.iter().any(|a| e.eq_ignore_ascii_case(a)));
    let its_core = arcade_source(core.as_str()).is_some()
        || prefs
            .systems()
            .any(|(system, cores)| system == ARCADE_ID && cores.contains(core));
    game_system.is_none()
        && archive
        && its_core
        && emu_library::systems().iter().any(|s| s.is_arcade())
}

/// Values of a coin setting that mean free play on their own, in the FinalBurn Neo drivers.
const FREE_PLAY: [&str; 3] = ["Free Play", "Freeplay", "Free_Play"];

/// Values that give free play only when the other coin slot has its counterpart too: the half asking for slot B, then
/// the one asking for slot A.
const BOTH_SLOTS: [(&str, &str); 5] = [
    (
        "Free Play (if coin B too) or 1C/1C",
        "Free Play (if coin A too) or 1C/1C",
    ),
    ("Free Play (if Coin B too)", "Free Play (if Coin A too)"),
    (
        "Free Play (if Coin B too) or 1/1",
        "Free Play (if Coin A too) or 1/1",
    ),
    (
        "1C/1C or Free Play (if Coin B too)",
        "1C/1C or Free Play (if Coin A too)",
    ),
    ("Free Plan if Coin B too", "Free Plan if Coin A too"),
];

/// The board settings that turn free play on, those the user set left out. `fbneo` only, and only the texts known to
/// mean free play: in doubt, nothing.
pub(crate) fn free_play(
    core: &CoreId,
    options: &[CoreOption],
    user_set: &dyn Fn(&str) -> bool,
) -> Vec<(String, String)> {
    if core.as_str() != "fbneo" {
        return Vec::new();
    }
    let board = || options.iter().filter(|o| o.key.starts_with(BOARD_SETTING));
    let mut found: Vec<(&str, &str)> = board()
        .filter_map(|o| Some((o.key.as_str(), alone(o)?)))
        .collect();
    // The two halves of a pair, only when the board has exactly one of each and both are free to be set.
    for (asks_b, asks_a) in BOTH_SLOTS {
        let halves = |text: &'static str| {
            board()
                .filter(|o| is_coin_setting(o))
                .filter_map(|o| Some((o.key.as_str(), value(o, text)?)))
                .collect::<Vec<_>>()
        };
        if let ([a], [b]) = (halves(asks_b).as_slice(), halves(asks_a).as_slice())
            && !user_set(a.0)
            && !user_set(b.0)
        {
            found.extend([*a, *b]);
        }
    }
    found
        .into_iter()
        .filter(|(key, _)| !user_set(key))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

/// The name of the setting; without categories the label is « [Dipswitch] Free play ».
fn name(option: &CoreOption) -> &str {
    option
        .label
        .strip_prefix("[Dipswitch] ")
        .unwrap_or(&option.label)
}

/// « Coin A », « Coinage », « GM - Coinage »... Elsewhere « Free Play » may be endless lives or a demo mode.
fn is_coin_setting(option: &CoreOption) -> bool {
    let name = name(option).to_ascii_lowercase();
    name.starts_with("coin") || name.contains("coinage")
}

/// The value of `option` that reads `text`, whatever the case.
fn value<'a>(option: &'a CoreOption, text: &str) -> Option<&'a str> {
    option
        .values
        .iter()
        .map(|v| v.value.as_str())
        .find(|v| v.eq_ignore_ascii_case(text))
}

/// The value that turns free play on by this setting alone: « On » when the setting is named « Free play » (Neo Geo),
/// else one of [`FREE_PLAY`] among the values of a coin setting.
fn alone(option: &CoreOption) -> Option<&str> {
    let named = name(option);
    if named.eq_ignore_ascii_case("Free play") || named.eq_ignore_ascii_case("Free_Play") {
        return value(option, "On");
    }
    is_coin_setting(option)
        .then(|| FREE_PLAY.iter().find_map(|text| value(option, text)))
        .flatten()
}

/// What each free play setting is worth without a choice of the user for this game: half a pair counts only if the
/// choices for every game (`of_core`) leave the pair whole.
fn layer(
    core: &CoreId,
    options: &[CoreOption],
    of_core: &dyn Fn(&str) -> bool,
) -> BTreeMap<String, String> {
    let applied = free_play(core, options, of_core);
    free_play(core, options, &|_| false)
        .into_iter()
        .filter(|set| of_core(&set.0) || applied.contains(set))
        .collect()
}

/// Turns free play on for a game just loaded, before its first image. `of_core` and `of_game`: the settings the user
/// chose for every game and for this one. Returns the free play [`layer`].
pub(crate) fn apply(
    emulator: &mut Emulator,
    core: &CoreId,
    of_core: &dyn Fn(&str) -> bool,
    of_game: &dyn Fn(&str) -> bool,
) -> BTreeMap<String, String> {
    let options = emulator.options();
    let mut changed = false;
    for (key, value) in free_play(core, &options, &|key| of_core(key) || of_game(key)) {
        if options.iter().any(|o| o.key == key && o.current == value) {
            continue;
        }
        match emulator.set_option(&key, &value) {
            Ok(()) => changed = true,
            Err(e) => tracing::warn!(
                "free play not set ({key}): {}",
                crate::ui::text::runtime_detail(&e)
            ),
        }
    }
    if changed {
        // The core reads its board settings at the load, which is over, and in `retro_reset`.
        emulator.reset();
    }
    layer(core, &options, of_core)
}

#[cfg(all(test, unix))]
#[allow(clippy::duplicate_mod)]
#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;

#[cfg(test)]
mod tests {
    use emu_runtime::CoreOptionValue;

    use super::*;

    fn option(key: &str, label: &str, values: &[&str]) -> CoreOption {
        CoreOption {
            key: key.to_owned(),
            label: label.to_owned(),
            info: None,
            category: None,
            values: values
                .iter()
                .map(|v| CoreOptionValue {
                    value: (*v).to_owned(),
                    label: (*v).to_owned(),
                })
                .collect(),
            default: values[0].to_owned(),
            current: values[0].to_owned(),
            visible: true,
        }
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn board() -> Vec<CoreOption> {
        vec![
            option(
                "fbneo-dipswitch-pacman-Coinage",
                "Coinage",
                &["1 Coin 1 Credit", "Free Play"],
            ),
            option(
                "fbneo-dipswitch-mslug-Free_play",
                "Free play",
                &["Off", "On"],
            ),
            // Without categories the core gives the long name.
            option(
                "fbneo-dipswitch-kof-Free_Play",
                "[Dipswitch] Free Play",
                &["Off", "On"],
            ),
            option(
                "fbneo-dipswitch-pacman-Demo_Sounds",
                "Demo Sounds",
                &["Off", "On"],
            ),
            option("fbneo-neogeo-mode", "Free play", &["Off", "On"]),
            option("fbneo-frameskip", "Frameskip", &["0", "Free Play"]),
        ]
    }

    fn core(id: &str) -> CoreId {
        CoreId::new(id).unwrap()
    }

    #[test]
    fn both_forms_of_free_play_are_found_among_the_board_settings_of_fbneo() {
        assert_eq!(
            free_play(&core("fbneo"), &board(), &|_| false),
            pairs(&[
                ("fbneo-dipswitch-pacman-Coinage", "Free Play"),
                ("fbneo-dipswitch-mslug-Free_play", "On"),
                ("fbneo-dipswitch-kof-Free_Play", "On"),
            ])
        );
    }

    fn coin(number: usize, name: &str, values: &[&str]) -> CoreOption {
        option(&format!("fbneo-dipswitch-game-{number}"), name, values)
    }

    fn set_on(options: &[CoreOption]) -> Vec<(String, String)> {
        free_play(&core("fbneo"), options, &|_| false)
    }

    fn chosen(list: &[(usize, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(n, v)| (format!("fbneo-dipswitch-game-{n}"), (*v).to_owned()))
            .collect()
    }

    // The texts below are those of the FinalBurn Neo drivers (src/burn/drv).
    const OUTRUN_A: &str = "Free Play (if coin B too) or 1C/1C";
    const OUTRUN_B: &str = "Free Play (if coin A too) or 1C/1C";

    /// The pairs of texts where free play needs both coin slots.
    const BOTH_SLOTS: [(&str, &str); 5] = [
        (OUTRUN_A, OUTRUN_B),
        ("Free Play (if Coin B too)", "Free Play (if Coin A too)"),
        (
            "Free Play (if Coin B too) or 1/1",
            "Free Play (if Coin A too) or 1/1",
        ),
        (
            "1C/1C or Free Play (if Coin B too)",
            "1C/1C or Free Play (if Coin A too)",
        ),
        ("Free Plan if Coin B too", "Free Plan if Coin A too"),
    ];

    #[test]
    fn free_play_asked_of_both_coin_slots_is_set_on_both() {
        for (a, b) in BOTH_SLOTS {
            // gaelco2 names both « Coinage »: the text alone says which slot it is.
            for names in [["Coin A", "Coin B"], ["Coinage", "Coinage"]] {
                let board = [
                    coin(0, names[0], &["1 Coin  1 Credit", a]),
                    coin(1, names[1], &["1 Coin  1 Credit", b]),
                ];
                assert_eq!(set_on(&board), chosen(&[(0, a), (1, b)]), "{a}");
            }
        }
    }

    #[test]
    fn half_a_pair_is_never_set() {
        let a = coin(0, "Coin A", &["1 Coin  1 Credit", OUTRUN_A]);
        let b = coin(1, "Coin B", &["1 Coin  1 Credit", OUTRUN_B]);
        assert!(set_on(std::slice::from_ref(&a)).is_empty(), "no B");
        assert!(set_on(std::slice::from_ref(&b)).is_empty(), "no A");
        let twice = [a.clone(), coin(2, "Coin A", &[OUTRUN_A]), b.clone()];
        assert!(set_on(&twice).is_empty(), "which A?");
        for users in ["fbneo-dipswitch-game-0", "fbneo-dipswitch-game-1"] {
            let board = [a.clone(), b.clone()];
            let set = free_play(&core("fbneo"), &board, &|key| key == users);
            assert!(set.is_empty(), "{users}: {set:?}");
        }
    }

    #[test]
    fn the_other_spellings_of_free_play() {
        // d_1942.
        let board = [
            coin(0, "Coin A", &["1 Coin  1 Play", "Freeplay"]),
            coin(1, "Coin B", &["1 Coin  1 Play", "Freeplay"]),
        ];
        assert_eq!(set_on(&board), chosen(&[(0, "Freeplay"), (1, "Freeplay")]));
        // d_funybubl, d_mahoudai, d_dogyuun, d_galaxian, d_pacman.
        for (name, value) in [
            ("Coin_A", "Free_Play"),
            ("Coin mode", "Free play"),
            ("Coin/Free play", "Free play"),
            ("GM - Coinage", "Freeplay"),
            ("Coinage", "Free Play"),
        ] {
            let board = [coin(0, name, &["1C 1C", value])];
            assert_eq!(set_on(&board), chosen(&[(0, value)]), "{name}");
        }
        // d_funybubl names its setting so, with On and Off.
        let board = [coin(0, "Free_Play", &["Off", "On"])];
        assert_eq!(set_on(&board), chosen(&[(0, "On")]));
    }

    #[test]
    fn in_doubt_nothing_is_set() {
        for (name, value) in [
            // Not a coin setting: there it means endless lives, a demo mode, a cabinet...
            ("Lives", "Free Play"),
            ("Lives", "Freeplay"),
            ("Bonus Coins", "Free Play"),
            ("Difficulty", "Free Play"),
            ("Mode", "Free Play"),
            ("Cabinet Setting", "2 Players, Freeplay"),
            // Texts that say something else.
            ("Coinage", "Free Play (Invalid)"),
            ("Coinage", "Service Mode/Free Play"),
            ("Coinage", "USA-Free Play"),
            ("Coin A", "Disabled/Free Play (if Coin B)"),
            ("Coin A", "Free Play (duplicate 1)"),
        ] {
            let board = [coin(0, name, &["1C 1C", value])];
            assert!(set_on(&board).is_empty(), "{name} {value}");
        }
        for name in [
            "Free Play (Not Working)",
            "Service Mode / Free Play",
            "Free Play & Invulnerability",
            "Unlimited Lives (If Free Play)",
        ] {
            let board = [coin(0, name, &["Off", "On"])];
            assert!(set_on(&board).is_empty(), "{name}");
        }
    }

    #[test]
    fn a_setting_of_the_user_is_left_alone() {
        let set = |key: &str| key == "fbneo-dipswitch-pacman-Coinage";
        assert_eq!(
            free_play(&core("fbneo"), &board(), &set),
            pairs(&[
                ("fbneo-dipswitch-mslug-Free_play", "On"),
                ("fbneo-dipswitch-kof-Free_Play", "On"),
            ])
        );
    }

    #[test]
    fn the_other_cores_are_not_touched() {
        for id in ["mame2003_plus", "geolith"] {
            assert!(
                free_play(&core(id), &board(), &|_| false).is_empty(),
                "{id}"
            );
        }
    }

    /// With the mock core, which only builds on Unix. Its settings come from the environment: each test runs itself
    /// again in a child process.
    #[cfg(unix)]
    mod on_a_core {
        use std::path::PathBuf;
        use std::process::Command;

        use egui::{Context, Pos2, RawInput, Rect, Shape, vec2};
        use emu_runtime::{NullInput, NullSink};

        use crate::app::App;
        use crate::lang::{self, Lang};
        use crate::ui::{EightBitView, Overlay, UiData};
        use crate::{Config, DataDirs, GameContent, LaunchOptions, PadStyle, Screen};

        use super::super::mock_core;

        const CHILD: &str = "EMU_UI_TEST_ARCADE_CHILD";

        /// `true` in the child, where the test goes on. `dips`: what the board of the game has.
        fn in_child(test: &str, dips: &str) -> bool {
            if std::env::var_os(CHILD).is_some() {
                return true;
            }
            let module = module_path!().split_once("::").unwrap().1;
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &format!("{module}::{test}"), "--test-threads=1"])
                .env(CHILD, "1")
                .env("MOCK_ARCADE_DIPS", dips)
                .env("MOCK_EXTENSIONS", "zip|7z")
                .status()
                .unwrap();
            assert!(status.success(), "child test failed");
            false
        }

        struct Bench {
            _tmp: tempfile::TempDir,
            dirs: DataDirs,
            core: PathBuf,
            game: PathBuf,
        }

        /// The arcade machine with `fbneo` and `mame2003_plus`, one of its games, and the mock core under `id`.
        fn bench(id: &str) -> Bench {
            use emu_library::{Catalog, CustomSystemDraft, DefinitionOrigin, write_custom};

            let tmp = tempfile::tempdir().unwrap();
            let root = std::fs::canonicalize(tmp.path()).unwrap();
            let dirs = DataDirs::under(&root.join("data"));
            dirs.create_all().unwrap();
            let draft = CustomSystemDraft {
                id: "arcade".into(),
                name: "Arcade".into(),
                database: None,
                extensions: vec!["zip".into(), "7z".into()],
                dats: Vec::new(),
                screenscraper: None,
                igdb: None,
                cores: vec!["fbneo".into(), "mame2003_plus".into()],
                ignored_firmware: Vec::new(),
                computer: false,
                origin: DefinitionOrigin {
                    core: "fbneo".into(),
                    info_name: None,
                    created_by: "8.5.0".into(),
                    created_unix: 1_764_028_800,
                },
            };
            write_custom(&dirs.custom_systems, &draft, &Catalog::official()).unwrap();
            let load = crate::publish_catalog(&dirs);
            assert!(load.problems.is_empty(), "{:?}", load.problems);
            let core = root.join(format!("{id}_libretro{}", std::env::consts::DLL_SUFFIX));
            std::fs::copy(mock_core::build(mock_core::Variant::Default), &core).unwrap();
            let folder = root.join("roms").join("arcade");
            std::fs::create_dir_all(&folder).unwrap();
            let game = folder.join("mock.zip");
            std::fs::write(&game, b"arcade game").unwrap();
            Bench {
                _tmp: tmp,
                dirs,
                core,
                game,
            }
        }

        impl Bench {
            fn start(&self, config: Config) -> App {
                let options = LaunchOptions {
                    core: self.core.clone(),
                    content: GameContent::Files(vec![self.game.clone()]),
                    computer: false,
                    dirs: self.dirs.clone(),
                    config,
                    scale: None,
                    audio: false,
                    gamepad: false,
                    exit_after_frames: None,
                    dump_last_frame: None,
                    screen: None,
                    dump_window: None,
                    launch: None,
                    auto_fast_load: true,
                    pad_device: None,
                    game_system: None,
                    region: None,
                    spec: None,
                    first_disk: None,
                };
                App::build(options, None, true).unwrap_or_else(|e| panic!("load: {e}"))
            }

            /// Runs one image and reads what the board of the mock core wrote.
            fn board(&self, app: &mut App) -> Vec<String> {
                app.emulator()
                    .run_frame(&mut NullInput, &mut NullSink)
                    .unwrap();
                let id = emu_runtime::core_id_from_path(&self.core);
                std::fs::read_to_string(self.dirs.saves.join(id).join("mock-dips.txt"))
                    .unwrap()
                    .lines()
                    .map(str::to_owned)
                    .collect()
            }
        }

        const COINAGE: &str = "fbneo-dipswitch-mock-Coinage";
        const NAMED: &str = "fbneo-dipswitch-mock-Free_play";
        const ONE_COIN: &str = "1 Coin 1 Credit";

        fn current(app: &mut App, key: &str) -> String {
            app.emulator()
                .options()
                .into_iter()
                .find(|o| o.key == key)
                .unwrap()
                .current
        }

        fn set_by_hand(config: &mut Config, key: &str, value: &str) {
            config
                .core_options
                .entry("fbneo".into())
                .or_default()
                .insert(key.into(), value.into());
        }

        #[test]
        fn free_play_is_on_before_the_first_image() {
            if !in_child("free_play_is_on_before_the_first_image", "value,named") {
                return;
            }
            let bench = bench("fbneo");
            let mut app = bench.start(Config::default());
            assert_eq!(
                bench.board(&mut app),
                ["reset", "first coinage=Free Play free_play=On demo=Off"]
            );
            // Nothing is written: neither a setting of the core nor one of the game.
            assert!(app.own_options().is_empty());
            let detached = app.detach();
            assert!(detached.config.core_options.is_empty());
            assert!(!bench.dirs.config_file.exists());
        }

        #[test]
        fn the_settings_of_the_user_stay() {
            if !in_child("the_settings_of_the_user_stay", "value,named") {
                return;
            }
            let bench = bench("fbneo");
            let mut config = Config::default();
            set_by_hand(&mut config, COINAGE, ONE_COIN);
            let mut app = bench.start(config.clone());
            assert_eq!(
                bench.board(&mut app),
                [
                    "reset",
                    "first coinage=1 Coin 1 Credit free_play=On demo=Off"
                ]
            );
            drop(app);
            // A setting of the game, then nothing left to change: no reset.
            let mut app = bench.start(config.clone());
            app.set_game_scope(true);
            app.set_option(NAMED, "Off");
            app.detach();
            drop(app);
            std::fs::remove_dir_all(bench.dirs.saves.join("fbneo")).unwrap();
            let mut app = bench.start(config);
            assert_eq!(
                bench.board(&mut app),
                ["first coinage=1 Coin 1 Credit free_play=Off demo=Off"]
            );
        }

        #[test]
        fn going_back_to_the_value_of_the_core_is_kept() {
            if !in_child("going_back_to_the_value_of_the_core_is_kept", "value") {
                return;
            }
            let bench = bench("fbneo");
            let mut app = bench.start(Config::default());
            // For this game.
            app.set_game_scope(true);
            app.set_option(COINAGE, ONE_COIN);
            assert_eq!(
                app.own_options().get(COINAGE).map(String::as_str),
                Some(ONE_COIN)
            );
            app.set_option(COINAGE, "Free Play");
            assert!(app.own_options().is_empty());
            app.set_option(COINAGE, ONE_COIN);
            app.default_game_options();
            assert_eq!(current(&mut app, COINAGE), "Free Play");
            assert!(app.own_options().is_empty());
            // For every game.
            app.set_game_scope(false);
            app.set_option(COINAGE, ONE_COIN);
            let saved = app.detach().config;
            assert_eq!(saved.core_options["fbneo"][COINAGE], ONE_COIN);
            app.set_option(COINAGE, "Free Play");
            assert!(app.detach().config.core_options.is_empty());
        }

        #[test]
        fn restoring_the_defaults_keeps_free_play_and_writes_nothing() {
            if !in_child(
                "restoring_the_defaults_keeps_free_play_and_writes_nothing",
                "value,named",
            ) {
                return;
            }
            let bench = bench("fbneo");
            let mut app = bench.start(Config::default());
            app.restore_default_options();
            assert_eq!(current(&mut app, COINAGE), "Free Play");
            assert_eq!(current(&mut app, NAMED), "On");
            assert!(app.detach().config.core_options.is_empty());
            // An explicit choice still turns it off, until the defaults are restored.
            app.set_option(COINAGE, ONE_COIN);
            app.set_option(NAMED, "Off");
            let chosen = app.detach().config;
            drop(app);
            std::fs::remove_dir_all(bench.dirs.saves.join("fbneo")).unwrap();
            let mut app = bench.start(chosen);
            assert_eq!(
                bench.board(&mut app),
                ["first coinage=1 Coin 1 Credit free_play=Off demo=Off"]
            );
            app.restore_default_options();
            assert_eq!(current(&mut app, COINAGE), "Free Play");
            assert_eq!(current(&mut app, NAMED), "On");
            assert!(app.detach().config.core_options.is_empty());
        }

        #[test]
        fn restoring_the_defaults_forgets_the_choices_of_this_game() {
            if !in_child(
                "restoring_the_defaults_forgets_the_choices_of_this_game",
                "value,named",
            ) {
                return;
            }
            let bench = bench("fbneo");
            let mut app = bench.start(Config::default());
            // In either scope.
            for this_game_only in [true, false] {
                app.set_game_scope(true);
                app.set_option(COINAGE, ONE_COIN);
                app.set_option(NAMED, "Off");
                app.set_game_scope(this_game_only);
                app.restore_default_options();
                assert_eq!(current(&mut app, COINAGE), "Free Play", "{this_game_only}");
                assert_eq!(current(&mut app, NAMED), "On", "{this_game_only}");
                assert!(app.own_options().is_empty(), "{this_game_only}");
                assert!(app.detach().config.core_options.is_empty());
            }
        }

        #[test]
        fn another_core_keeps_its_settings() {
            if !in_child("another_core_keeps_its_settings", "value,named") {
                return;
            }
            let bench = bench("mame2003_plus");
            let mut app = bench.start(Config::default());
            assert_eq!(
                bench.board(&mut app),
                ["first coinage=1 Coin 1 Credit free_play=Off demo=Off"]
            );
        }

        #[test]
        fn a_board_without_free_play_is_not_reset() {
            if !in_child("a_board_without_free_play_is_not_reset", "none") {
                return;
            }
            let bench = bench("fbneo");
            let mut app = bench.start(Config::default());
            assert_eq!(
                bench.board(&mut app),
                ["first coinage=- free_play=- demo=Off"]
            );
        }

        /// The texts of one screen of the game menu, `arcade` being what the game published.
        fn screen_texts(screen: Screen, arcade: bool, language: Lang) -> String {
            let ctx = Context::default();
            let config = Config::default();
            let mut overlay = Overlay::default();
            overlay.open(screen);
            let eightbit = EightBitView::default();
            let overrides = std::collections::BTreeMap::new();
            let data = UiData {
                states_refused: false,
                game: "game",
                core_id: "fbneo",
                style: PadStyle::Generic,
                config: &config,
                slot: 0,
                slots: &[],
                picture: None,
                options: &[],
                categories: &[],
                hosted: false,
                stats: None,
                now: std::time::Instant::now(),
                computer: None,
                disks: None,
                game_scope: false,
                game_overrides: &overrides,
                dos: false,
                featured: None,
                soundfont_hint: false,
                eightbit: &eightbit,
                pad_dualshock: None,
                pad_names: &[],
                kept_copy: None,
                last_copies: &[],
            };
            let keys = arcade.then(|| crate::arcade_free_play::CoinKeys {
                coin: vec![winit::keyboard::KeyCode::ShiftRight],
                start: vec![winit::keyboard::KeyCode::Enter],
            });
            let mut texts = String::new();
            // The first passes only measure the windows.
            for _ in 0..3 {
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 2000.0))),
                    ..RawInput::default()
                };
                let mut out = ctx.run_pass(raw, |ctx| {
                    lang::set(ctx, language);
                    crate::arcade_free_play::publish(ctx, keys.clone());
                    crate::ui::show(ctx, &mut overlay, &data);
                });
                out.textures_delta.clear();
                texts.clear();
                for clipped in out.shapes {
                    collect(&clipped.shape, &mut texts);
                }
            }
            texts
        }

        fn collect(shape: &Shape, out: &mut String) {
            match shape {
                Shape::Text(t) => {
                    out.push_str(t.galley.text());
                    out.push('\n');
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }

        #[test]
        fn the_keys_screen_and_the_help_say_how_to_insert_a_coin() {
            // The keys shown on the keys screen are those of the profile: Generic pad, built-in layout.
            let keys = Config::default().keymap_for("fbneo", PadStyle::Generic);
            let name = |button| {
                keys.keys_for(0, button)
                    .into_iter()
                    .map(|k| crate::ui::text::key_label(Lang::Fr, k))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let coin = name(emu_runtime::JoypadButton::Select);
            let start = name(emu_runtime::JoypadButton::Start);
            let shown = screen_texts(Screen::Keys, true, Lang::Fr);
            assert!(
                shown.contains(&format!(
                    "Arcade : Select met une pièce (touche {coin}), Start démarre (touche {start})."
                )),
                "{shown}"
            );
            assert!(!screen_texts(Screen::Keys, false, Lang::Fr).contains("Arcade :"));
            let help = screen_texts(Screen::Help, true, Lang::En);
            assert!(
                help.contains("Arcade: Select inserts a coin (key "),
                "{help}"
            );
            assert!(
                help.contains("MAME 2003-Plus has its own menu for free play."),
                "{help}"
            );
            assert!(!screen_texts(Screen::Help, false, Lang::En).contains("Arcade:"));
        }

        #[test]
        fn an_archive_of_the_arcade_machine_is_known_as_such() {
            if !in_child("an_archive_of_the_arcade_machine_is_known_as_such", "none") {
                return;
            }
            let bench = bench("fbneo");
            assert!(bench.start(Config::default()).plays_arcade());
            // The same core, a file that is not an archive.
            let other = Bench {
                game: bench.game.with_extension("bin"),
                _tmp: tempfile::tempdir().unwrap(),
                dirs: bench.dirs.clone(),
                core: bench.core.clone(),
            };
            std::fs::write(&other.game, b"not arcade").unwrap();
            assert!(!other.start(Config::default()).plays_arcade());
        }
    }
}
