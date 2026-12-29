// The mock core only builds on Unix.
#![cfg(unix)]
// `std::env::set_var` is `unsafe` (edition 2024).
#![allow(unsafe_code)]
//! Vertical screens through `Emulator` (design v8.5 §9), on the mock core ("v8.5 protocol" in the header of
//! `tests/mock-core/mock_core.c`): `frame()` is upright and `av_info()` describes the upright image.
//! With `MOCK_GEOMETRY`, the pixel sent at column x of row y is RGB (x & 255, y, x >> 8).
//! `MOCK_*` variables are process-global: a single test runs the scenarios in sequence.

#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::path::Path;

use emu_runtime::{
    Emulator, EmulatorOptions, FrameStatus, GameGeometry, NullInput, NullSink, RetroKey,
};
use mock_core::Variant;
use test_dir::TestDir;

const VARS: [&str; 6] = [
    "MOCK_ROTATION",
    "MOCK_ROTATION_RUN",
    "MOCK_ROTATION_RESET",
    "MOCK_GEOMETRY",
    "MOCK_GEOMETRY_RESET",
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

/// Field order: the emulator is dropped before its directory.
struct Game {
    emu: Emulator,
    _tmp: TestDir,
}

fn try_load(
    lib: &Path,
    tmp: &TestDir,
    vars: &[(&str, &str)],
) -> Result<Emulator, emu_runtime::RuntimeError> {
    set_protocol(vars);
    let data = tmp.path().join("data");
    let rom = tmp.path().join("game.bin");
    std::fs::write(&rom, b"mock content").unwrap();
    let options = EmulatorOptions {
        system_dir: data.join("system"),
        save_dir: data.join("saves"),
        cache_dir: data.join("cache"),
        state_dir: data.join("states"),
        assets_dir: data.join("assets"),
        ..EmulatorOptions::default()
    };
    Emulator::load(lib, &rom, options)
}

fn start(lib: &Path, vars: &[(&str, &str)]) -> Game {
    let tmp = TestDir::new();
    let emu = try_load(lib, &tmp, vars).unwrap();
    Game { emu, _tmp: tmp }
}

impl Game {
    fn run(&mut self) -> FrameStatus {
        self.emu.run_frame(&mut NullInput, &mut NullSink).unwrap()
    }

    fn size(&self) -> (u32, u32) {
        (self.emu.frame().width(), self.emu.frame().height())
    }

    fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let at = (y * self.emu.frame().width() + x) as usize * 4;
        self.emu.frame().pixels()[at..at + 3].try_into().unwrap()
    }

    /// Top left, top right, bottom left, bottom right.
    fn corners(&self) -> [[u8; 3]; 4] {
        let (right, bottom) = (self.size().0 - 1, self.size().1 - 1);
        [
            self.rgb(0, 0),
            self.rgb(right, 0),
            self.rgb(0, bottom),
            self.rgb(right, bottom),
        ]
    }

    fn geometry(&self) -> GameGeometry {
        self.emu.av_info().geometry
    }
}

fn geometry(width: u32, height: u32, aspect_ratio: f32) -> GameGeometry {
    GameGeometry {
        base_width: width,
        base_height: height,
        max_width: width,
        max_height: height,
        aspect_ratio,
    }
}

#[test]
fn vertical_screens_on_mock_core() {
    let lib = mock_core::build(Variant::Default);
    each_direction_shows_the_image_upright(&lib);
    a_wide_image_is_turned_whole(&lib);
    both_ways_of_announcing_give_the_same_upright_image(&lib);
    a_change_during_the_game(&lib);
    a_change_during_a_reset(&lib);
    another_event_of_a_reset_is_reported_once(&lib);
    a_repeated_image_keeps_the_last_one(&lib);
    the_picture_of_a_state_is_upright(&lib);
    the_next_game_starts_unrotated(&lib);
    #[cfg(target_os = "linux")]
    the_next_game_starts_unrotated(&mock_core::build(Variant::NoDelete));
    set_protocol(&[]);
}

fn each_direction_shows_the_image_upright(lib: &Path) {
    // 256x240 sent. Its corners: top left, top right, bottom left, bottom right.
    let (tl, tr, bl, br) = ([0, 0, 0], [255, 0, 0], [0, 239, 0], [255, 239, 0]);
    for (turns, size, corners, inner) in [
        ("0", (256, 240), [tl, tr, bl, br], [10, 20, 0]),
        // 90 degrees counter-clockwise: the right edge goes to the top.
        ("1", (240, 256), [tr, br, tl, bl], [235, 10, 0]),
        ("2", (256, 240), [br, bl, tr, tl], [245, 219, 0]),
        // 270 degrees: the left edge goes to the top.
        ("3", (240, 256), [bl, tl, br, tr], [20, 229, 0]),
    ] {
        let mut game = start(
            lib,
            &[("MOCK_ROTATION", turns), ("MOCK_GEOMETRY", "256x240,0.75")],
        );
        // Already upright right after the load, before any image.
        assert_eq!(game.geometry(), geometry(size.0, size.1, 0.75), "{turns}");
        game.run();
        assert_eq!(game.size(), size, "{turns}");
        assert_eq!(game.corners(), corners, "{turns}");
        assert_eq!(game.rgb(10, 20), inner, "{turns}");
    }
}

/// Columns above 255 carry 1 in blue.
fn a_wide_image_is_turned_whole(lib: &Path) {
    let mut game = start(lib, &[("MOCK_ROTATION", "1"), ("MOCK_GEOMETRY", "320x224")]);
    game.run();
    assert_eq!(game.size(), (224, 320));
    assert_eq!(
        game.corners(),
        [[63, 0, 1], [63, 223, 1], [0, 0, 0], [0, 223, 0]]
    );
}

fn both_ways_of_announcing_give_the_same_upright_image(lib: &Path) {
    for (sent, turns, expected) in [
        ("288x224,0.75", "1", geometry(224, 288, 0.75)),
        ("288x224,1.3333334", "1", geometry(224, 288, 0.75)),
        ("256x240,1.3333334", "3", geometry(240, 256, 0.75)),
        ("224x224,1", "1", geometry(224, 224, 1.0)),
        ("256x240,0", "1", geometry(240, 256, 0.9375)),
        ("288x224,1.3333334", "2", geometry(288, 224, 4.0 / 3.0)),
        ("256x240,0", "0", geometry(256, 240, 0.0)),
    ] {
        let game = start(lib, &[("MOCK_ROTATION", turns), ("MOCK_GEOMETRY", sent)]);
        let got = game.geometry();
        assert!(
            (got.aspect_ratio - expected.aspect_ratio).abs() < 1e-6,
            "{sent} {turns}: {got:?}"
        );
        assert_eq!(
            GameGeometry {
                aspect_ratio: expected.aspect_ratio,
                ..got
            },
            expected,
            "{sent} {turns}"
        );
    }
}

fn a_change_during_the_game(lib: &Path) {
    let mut game = start(
        lib,
        &[
            ("MOCK_ROTATION_RUN", "1,1"),
            ("MOCK_GEOMETRY", "256x240,0.75"),
        ],
    );
    assert!(!game.run().av_info_changed);
    assert_eq!(game.size(), (256, 240));
    assert_eq!(game.geometry(), geometry(256, 240, 0.75));
    assert!(game.run().av_info_changed);
    assert_eq!(game.size(), (240, 256));
    assert_eq!(game.rgb(0, 0), [255, 0, 0]);
    assert_eq!(game.geometry(), geometry(240, 256, 0.75));
    assert!(!game.run().av_info_changed);
    drop(game);

    // And back.
    let mut game = start(
        lib,
        &[
            ("MOCK_ROTATION", "1"),
            ("MOCK_ROTATION_RUN", "1,0"),
            ("MOCK_GEOMETRY", "256x240,1.25"),
        ],
    );
    game.run();
    assert_eq!(game.geometry(), geometry(240, 256, 0.8));
    assert!(game.run().av_info_changed);
    assert_eq!(game.size(), (256, 240));
    assert_eq!(game.geometry(), geometry(256, 240, 1.25));
}

/// The geometry is that of the image on screen: it changes with the next image, not with the reset.
fn a_change_during_a_reset(lib: &Path) {
    let vars = [
        ("MOCK_ROTATION_RESET", "1"),
        ("MOCK_GEOMETRY", "256x240,0.75"),
    ];
    for with_keys in [false, true] {
        let reset = |game: &mut Game| {
            if with_keys {
                let shift = RetroKey::from_name("lshift").unwrap();
                game.emu.reset_with_keys(&[shift]);
            } else {
                game.emu.reset();
            }
        };
        let mut game = start(lib, &vars);
        game.run();
        reset(&mut game);
        assert_eq!(game.size(), (256, 240), "{with_keys}");
        assert_eq!(game.geometry(), geometry(256, 240, 0.75), "{with_keys}");
        assert!(game.run().av_info_changed, "{with_keys}");
        assert_eq!(game.size(), (240, 256));
        assert_eq!(game.geometry(), geometry(240, 256, 0.75));
        assert!(!game.run().av_info_changed, "reported once");
        drop(game);

        // No image yet: nothing to stay in step with, upright at once (design v8.5 §12, free play).
        let mut game = start(lib, &vars);
        reset(&mut game);
        assert_eq!(game.geometry(), geometry(240, 256, 0.75), "{with_keys}");
        assert!(game.run().av_info_changed, "{with_keys}");
        assert_eq!(game.size(), (240, 256));
        assert!(!game.run().av_info_changed, "reported once");
    }
}

/// An event of `retro_reset` other than a rotation (SET_GEOMETRY) reaches the next `run_frame`, once.
fn another_event_of_a_reset_is_reported_once(lib: &Path) {
    let vars = [
        ("MOCK_GEOMETRY", "256x240,1.25"),
        ("MOCK_GEOMETRY_RESET", "200x160,1.5"),
    ];
    let expected = GameGeometry {
        base_width: 200,
        base_height: 160,
        // SET_GEOMETRY leaves the maximum as it was.
        max_width: 256,
        max_height: 240,
        aspect_ratio: 1.5,
    };
    for images_before in [0, 1] {
        let mut game = start(lib, &vars);
        for _ in 0..images_before {
            assert!(!game.run().av_info_changed);
        }
        game.emu.reset();
        assert!(game.run().av_info_changed, "{images_before}");
        assert_eq!(game.geometry(), expected, "{images_before}");
        assert_eq!(game.size(), (200, 160), "{images_before}");
        assert!(!game.run().av_info_changed, "reported once");
    }
}

fn a_repeated_image_keeps_the_last_one(lib: &Path) {
    let mut game = start(
        lib,
        &[
            ("MOCK_ROTATION", "1"),
            ("MOCK_GEOMETRY", "256x240,0.75"),
            ("MOCK_DUPE_AT_FRAME", "1"),
        ],
    );
    assert!(game.run().video_updated);
    let upright = game.emu.frame().clone();
    assert!(!game.run().video_updated);
    assert_eq!(*game.emu.frame(), upright);
    drop(game);

    // A rotation asked for with no new image: the next image will be turned, not this one.
    let mut game = start(
        lib,
        &[
            ("MOCK_ROTATION_RUN", "1,1"),
            ("MOCK_GEOMETRY", "256x240,0.75"),
            ("MOCK_DUPE_AT_FRAME", "1"),
        ],
    );
    game.run();
    let lying = game.emu.frame().clone();
    game.run();
    assert_eq!(*game.emu.frame(), lying);
    assert_eq!(game.geometry(), geometry(256, 240, 0.75));
    // `retro_reset` rewinds the mock's counter: it sends a real image again, and no event of its own.
    game.emu.reset();
    assert!(game.run().av_info_changed, "the change is not lost");
    assert_eq!(game.size(), (240, 256));
    assert_eq!(game.geometry(), geometry(240, 256, 0.75));
}

fn the_picture_of_a_state_is_upright(lib: &Path) {
    let (tl, tr, bl, br) = ([0, 0, 0], [255, 0, 0], [0, 239, 0], [255, 239, 0]);
    for (turns, corners) in [("1", [tr, br, tl, bl]), ("3", [bl, tl, br, tr])] {
        let mut game = start(
            lib,
            &[("MOCK_ROTATION", turns), ("MOCK_GEOMETRY", "256x240,0.75")],
        );
        game.run();
        game.emu.save_state(0).unwrap();
        let picture = game.emu.state_preview(0).1.expect("a picture");
        assert_eq!((picture.width(), picture.height()), (120, 160), "{turns}");
        for ((x, y), corner) in [(0, 0), (119, 0), (0, 159), (119, 159)]
            .into_iter()
            .zip(corners)
        {
            let at = (y * 120 + x) * 4;
            let rgb = &picture.pixels()[at..at + 3];
            // A pixel is the average of 2 or 3 of the image, then loses 3 bits.
            let near = rgb.iter().zip(corner).all(|(&a, b)| a.abs_diff(b) < 10);
            assert!(near, "{turns} {x},{y}: {rgb:?} for {corner:?}");
        }
    }
}

fn the_next_game_starts_unrotated(lib: &Path) {
    let geometry_only = [("MOCK_GEOMETRY", "256x240,1.25")];
    let turned = [("MOCK_ROTATION", "1"), ("MOCK_GEOMETRY", "256x240,1.25")];
    let unrotated = || {
        let mut game = start(lib, &geometry_only);
        assert_eq!(game.geometry(), geometry(256, 240, 1.25));
        assert!(!game.run().av_info_changed);
        assert_eq!(game.size(), (256, 240));
        assert_eq!(
            game.corners(),
            [[0, 0, 0], [255, 0, 0], [0, 239, 0], [255, 239, 0]]
        );
    };
    start(lib, &turned).run();
    unrotated();
    // A game refused after its request leaves nothing behind either.
    let tmp = TestDir::new();
    let refused = [
        ("MOCK_ROTATION", "1,fail"),
        ("MOCK_GEOMETRY", "256x240,1.25"),
    ];
    assert!(try_load(lib, &tmp, &refused).is_err());
    unrotated();
}
