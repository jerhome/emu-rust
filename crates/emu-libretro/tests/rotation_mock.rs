// The mock core only builds on Unix.
#![cfg(unix)]
// `std::env::set_var` is `unsafe` (edition 2024).
#![allow(unsafe_code)]
//! `RETRO_ENVIRONMENT_SET_ROTATION` through `Core` (design v8.5 §9), on the mock core ("v8.5 protocol" in the header
//! of `tests/mock-core/mock_core.c`). Expected values come from libretro.h: 0, 1, 2, 3 = 0, 90, 180, 270 degrees
//! counter-clockwise; the call returns false when the frontend cannot do it.
//! `MOCK_*` variables are process-global: a single test runs the scenarios in sequence.

#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;

use std::path::{Path, PathBuf};

use emu_libretro::{Core, CoreConfig, FrontendHandler, InputQuery, Rotation, VideoFrame};

const VARS: [&str; 5] = [
    "MOCK_ROTATION",
    "MOCK_ROTATION_RUN",
    "MOCK_ROTATION_RESET",
    "MOCK_GEOMETRY",
    "MOCK_DUPE_AT_FRAME",
];

/// Sets exactly `vars` among the variables of this file.
fn set_protocol(vars: &[(&str, &str)]) {
    for name in VARS {
        // SAFETY: the only test of this binary; no other thread reads or writes the environment meanwhile.
        unsafe { std::env::remove_var(name) };
    }
    for (name, value) in vars {
        assert!(
            VARS.contains(name),
            "{name} would leak into later scenarios"
        );
        // SAFETY: as above.
        unsafe { std::env::set_var(name, value) };
    }
}

struct Sent {
    width: u32,
    height: u32,
    rotation: Rotation,
    data: Vec<u8>,
}

/// Every video call, in order; `None` for a repeated image.
#[derive(Default)]
struct Screen(Vec<Option<Sent>>);

impl FrontendHandler for Screen {
    fn video_refresh(&mut self, frame: Option<VideoFrame<'_>>) {
        self.0.push(frame.map(|f| Sent {
            width: f.width,
            height: f.height,
            rotation: f.rotation,
            data: f.data.to_vec(),
        }));
    }
    fn audio_samples(&mut self, _samples: &[i16]) {}
    fn input_poll(&mut self) {}
    fn input_state(&mut self, _query: InputQuery) -> i16 {
        0
    }
}

struct Game {
    dir: PathBuf,
    core: Core,
}

impl Game {
    /// Loads the core, not the game yet.
    fn new(lib: &Path, name: &str) -> Self {
        let dir = mock_core::output_dir()
            .join("emu-libretro-rotation")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("saves")).unwrap();
        std::fs::write(dir.join("game.mock"), b"mock content").unwrap();
        let core = Core::load(
            lib,
            CoreConfig {
                system_dir: dir.join("system"),
                save_dir: dir.join("saves"),
                assets_dir: dir.join("assets"),
                variables: Vec::new(),
                provide_vfs: false,
                copy_dir: Some(dir.join("copies")),
                fastforward_override: false,
                variable_state_size: false,
            },
        )
        .unwrap();
        Self { dir, core }
    }

    fn started(lib: &Path, name: &str, vars: &[(&str, &str)]) -> Self {
        set_protocol(vars);
        let mut game = Self::new(lib, name);
        game.load().unwrap();
        game
    }

    fn load(&mut self) -> Result<emu_libretro::AvInfo, emu_libretro::LibretroError> {
        self.core.load_game(&self.dir.join("game.mock"))
    }

    /// One run: the rotation carried by its image, and whether the frontend is told to read `av_info` again.
    fn run(&mut self) -> (Rotation, bool) {
        let mut screen = Screen::default();
        let events = self.core.run(&mut screen).unwrap();
        let [Some(sent)] = &screen.0[..] else {
            panic!("expected one image, got {} calls", screen.0.len());
        };
        (sent.rotation, events.av_info_changed)
    }

    /// What the core was answered, one line per request.
    fn answers(&self) -> String {
        std::fs::read_to_string(self.dir.join("saves").join("mock-rotation.txt"))
            .unwrap_or_default()
    }
}

#[test]
fn rotation_on_mock_core() {
    let lib = mock_core::build(mock_core::Variant::Default);
    each_value_reaches_the_frame(&lib);
    refused_requests_change_nothing(&lib);
    a_change_during_the_game_is_reported(&lib);
    a_change_during_a_reset_is_reported(&lib);
    the_next_game_starts_unrotated(&lib);
    without_a_request_nothing_changes(&lib);
    the_image_is_passed_as_sent(&lib);
    #[cfg(target_os = "linux")]
    a_resident_core_starts_unrotated();
    set_protocol(&[]);
}

fn each_value_reaches_the_frame(lib: &Path) {
    for (turns, expected) in [
        ("0", Rotation::None),
        ("1", Rotation::Quarter),
        ("2", Rotation::Half),
        ("3", Rotation::ThreeQuarters),
    ] {
        let mut game = Game::started(lib, "values", &[("MOCK_ROTATION", turns)]);
        assert_eq!(game.answers(), format!("load {turns}=1\n"));
        assert_eq!(game.core.rotation(), expected, "right after the load");
        assert_eq!(game.run().0, expected, "{turns}");
        assert_eq!(game.core.rotation(), expected);
    }
}

fn refused_requests_change_nothing(lib: &Path) {
    let mut game = Game::started(lib, "refused-first", &[("MOCK_ROTATION", "4,null")]);
    assert_eq!(game.answers(), "load 4=0\nload null=0\n");
    assert_eq!(game.run(), (Rotation::None, false));
    drop(game);

    // The value accepted before stays, at the load as during the game.
    let mut game = Game::started(
        lib,
        "refused-later",
        &[
            ("MOCK_ROTATION", "0,3,4,null"),
            ("MOCK_ROTATION_RUN", "1,4294967295,null"),
        ],
    );
    assert_eq!(game.run(), (Rotation::ThreeQuarters, false));
    assert_eq!(game.run(), (Rotation::ThreeQuarters, false));
    assert_eq!(game.core.rotation(), Rotation::ThreeQuarters);
    assert_eq!(
        game.answers(),
        "load 0=1\nload 3=1\nload 4=0\nload null=0\nrun 4294967295=0\nrun null=0\n"
    );
}

fn a_change_during_the_game_is_reported(lib: &Path) {
    let mut game = Game::started(
        lib,
        "change",
        &[("MOCK_ROTATION", "1"), ("MOCK_ROTATION_RUN", "2,2")],
    );
    // The load itself is not a change: the frontend reads the values it returns.
    assert_eq!(game.run(), (Rotation::Quarter, false));
    assert_eq!(game.run(), (Rotation::Quarter, false));
    assert_eq!(game.run(), (Rotation::Half, true), "third run");
    assert_eq!(game.core.rotation(), Rotation::Half);
    assert_eq!(game.run(), (Rotation::Half, false), "reported once");
    drop(game);

    // Asking again for the value in force is accepted, and is not a change.
    let mut game = Game::started(
        lib,
        "same",
        &[("MOCK_ROTATION", "1"), ("MOCK_ROTATION_RUN", "1,1")],
    );
    game.run();
    assert_eq!(game.run(), (Rotation::Quarter, false));
    assert_eq!(game.answers(), "load 1=1\nrun 1=1\n");
}

fn a_change_during_a_reset_is_reported(lib: &Path) {
    let vars = [("MOCK_ROTATION", "1"), ("MOCK_ROTATION_RESET", "3")];

    let mut game = Game::started(lib, "reset", &vars);
    game.run();
    game.core.reset();
    assert_eq!(game.run(), (Rotation::ThreeQuarters, true));
    assert_eq!(game.run(), (Rotation::ThreeQuarters, false));
    drop(game);

    let mut game = Game::started(lib, "reset-with", &vars);
    game.run();
    game.core.reset_with(&mut Screen::default());
    assert_eq!(game.core.rotation(), Rotation::ThreeQuarters);
    assert_eq!(game.run(), (Rotation::ThreeQuarters, true));
    assert_eq!(game.run(), (Rotation::ThreeQuarters, false));
}

fn the_next_game_starts_unrotated(lib: &Path) {
    // Same core, still loaded.
    let mut game = Game::started(lib, "next", &[("MOCK_ROTATION", "1")]);
    assert_eq!(game.run().0, Rotation::Quarter);
    game.core.unload_game();
    assert_eq!(game.core.rotation(), Rotation::None);
    set_protocol(&[]);
    game.load().unwrap();
    assert_eq!(game.core.rotation(), Rotation::None);
    assert_eq!(game.run(), (Rotation::None, false));
    drop(game);

    // A game refused after its request leaves nothing behind either.
    set_protocol(&[("MOCK_ROTATION", "1,fail")]);
    let mut game = Game::new(lib, "next-after-failure");
    assert!(game.load().is_err());
    assert_eq!(game.answers(), "load 1=1\n");
    assert_eq!(game.core.rotation(), Rotation::None);
    set_protocol(&[]);
    game.load().unwrap();
    assert_eq!(game.run(), (Rotation::None, false));
}

/// The library stays mapped after unloading (ADR 0022): its second load, from a private copy, starts from zero.
#[cfg(target_os = "linux")]
fn a_resident_core_starts_unrotated() {
    let lib = mock_core::build(mock_core::Variant::NoDelete);
    let mut game = Game::started(&lib, "resident", &[("MOCK_ROTATION", "1")]);
    assert_eq!(game.run().0, Rotation::Quarter);
    drop(game);
    let mut game = Game::started(&lib, "resident", &[]);
    assert_eq!(game.core.rotation(), Rotation::None);
    assert_eq!(game.run(), (Rotation::None, false));
}

fn without_a_request_nothing_changes(lib: &Path) {
    let mut game = Game::started(lib, "none", &[]);
    assert_eq!(game.core.rotation(), Rotation::None);
    for _ in 0..12 {
        assert_eq!(game.run(), (Rotation::None, false));
    }
    assert_eq!(game.answers(), "");
}

/// The crate reports the rotation and touches neither the pixels nor the announced geometry (the runtime turns the
/// image). Also pins the coordinate chart the runtime tests rely on.
fn the_image_is_passed_as_sent(lib: &Path) {
    let geometries = [
        (256u32, 240u32, "0.75", 0.75f32),
        (256, 240, "1.3333334", 4.0 / 3.0),
        (320, 256, "1.25", 1.25),
        (3, 2, "0", 0.0),
    ];
    for (width, height, aspect, announced) in geometries {
        let geometry = format!("{width}x{height},{aspect}");
        let mut game = Game::started(
            lib,
            "chart",
            &[
                ("MOCK_ROTATION", "1"),
                ("MOCK_GEOMETRY", &geometry),
                ("MOCK_DUPE_AT_FRAME", "1"),
            ],
        );
        let av = game.core.av_info().unwrap().geometry;
        assert_eq!((av.base_width, av.base_height), (width, height));
        assert_eq!((av.max_width, av.max_height), (width, height));
        assert!((av.aspect_ratio - announced).abs() < 1e-6, "{geometry}");

        let mut screen = Screen::default();
        game.core.run(&mut screen).unwrap();
        game.core.run(&mut screen).unwrap();
        let [Some(sent), None] = &screen.0[..] else {
            panic!("expected an image then a repeat");
        };
        assert_eq!((sent.width, sent.height), (width, height));
        assert_eq!(sent.rotation, Rotation::Quarter);
        let expected: Vec<u8> = (0..height)
            .flat_map(|y| (0..width).map(move |x| ((x & 0xff) << 16) | (y << 8) | (x >> 8)))
            .flat_map(u32::to_ne_bytes)
            .collect();
        assert!(sent.data == expected, "{geometry}: pixels");
    }
}
