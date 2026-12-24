//! Do the savestates of the cores that write into floppies remember where the floppies were (#17)? A working-copy
//! folder deleted then made again may get another number (`<game> (2).disks`): what does the core read, and above all
//! write, once an older state is loaded?
//!
//! All tests are `#[ignore]`: run `scripts/fetch-test-assets.sh` then
//! `cargo test -p emu-runtime --test disk_paths_in_states -- --ignored --nocapture`. The floppies are generated: they
//! wait for the player, copy the sector [`READ`] to the sector [`WRITTEN`], then stop.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

use emu_runtime::{
    CollectSink, ContentSpec, Emulator, EmulatorOptions, InputBackend, MediaPolicy, MediaRules,
    MediaSet, MouseButton, NullInput, RetroKey, ScriptedInput, prepare_media,
};

/// One libretro core per process (ADR 0008): tests must not overlap.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    fs::canonicalize(root).unwrap()
}

fn require(path: PathBuf) -> PathBuf {
    assert!(
        path.is_file(),
        "missing test asset {}: lancer scripts/fetch-test-assets.sh",
        path.display()
    );
    path
}

#[derive(Clone, Copy)]
enum Machine {
    /// 880 KB, 11 sectors per track.
    Amiga,
    /// 720 KB, 9 sectors per track.
    AtariSt,
}

struct Bench {
    core: &'static str,
    machine: Machine,
    options: &'static [(&'static str, &'static str)],
    /// Frames until the program of the floppy waits.
    boot: u64,
}

/// Options of `cores.toml`.
const PUAE_OPTIONS: &[(&str, &str)] = &[
    ("puae_mapper_select", "---"),
    ("puae_mapper_mouse_toggle", "---"),
    ("puae_physicalmouse", "enabled"),
    ("puae_floppy_write_redirect", "disabled"),
];

const PUAE: Bench = Bench {
    core: "puae",
    machine: Machine::Amiga,
    options: PUAE_OPTIONS,
    boot: 900,
};
const PUAE_2021: Bench = Bench {
    core: "puae2021",
    ..PUAE
};
const HATARI: Bench = Bench {
    core: "hatari",
    machine: Machine::AtariSt,
    options: &[("hatari_vkbd", "disabled")],
    boot: 600,
};

/// Marks in the sector [`READ`]: the image of the first session, its copy once moved, the disk of the other game.
const FIRST: &str = "MARK first session";
const SECOND: &str = "MARK second copy";
const OTHER: &str = "MARK other game";

const READ: u16 = 60;
const WRITTEN: u16 = 70;

impl Machine {
    /// Offset of the first sector of a cylinder.
    fn offset(self, cylinder: u16) -> usize {
        let sectors = match self {
            Machine::Amiga => 11,
            Machine::AtariSt => 9,
        };
        usize::from(cylinder) * 2 * sectors * 512
    }

    fn floppy(self, dir: &Path) -> PathBuf {
        match self {
            Machine::Amiga => amiga_floppy(dir),
            Machine::AtariSt => st_floppy(dir),
        }
    }

    /// What the program waits for, from frame `base`.
    fn go(self, base: u64) -> ScriptedInput {
        match self {
            Machine::Amiga => ScriptedInput::new().mouse(
                0,
                0,
                1 << (MouseButton::Left as u8),
                base + 5..base + 30,
            ),
            Machine::AtariSt => {
                ScriptedInput::new().key(RetroKey::from_name("a").unwrap(), base + 5..base + 15)
            }
        }
    }
}

fn words(code: &[u16]) -> Vec<u8> {
    code.iter().flat_map(|w| w.to_be_bytes()).collect()
}

/// Boot block: `trackdisk.device` through the request the boot code gets in `a1`.
fn amiga_floppy(dir: &Path) -> PathBuf {
    let (r, w) = (
        Machine::Amiga.offset(READ) as u32,
        Machine::Amiga.offset(WRITTEN) as u32,
    );
    let mut code = vec![
        0x2A49, // move.l a1,a5
        0x203C, 0, 512,    // move.l #512,d0
        0x7202, // moveq #2,d1 (chip memory)
        0x4EAE, 0xFF3A, // jsr AllocMem(a6)
        0x2640, // move.l d0,a3
        0x33FC, 0x000F, 0x00DF, 0xF180, // move.w #$00f,$dff180
        0x0839, 6, 0x00BF, 0xE001, // btst #6,$bfe001 (left button)
        0x66EE, // bne.s, to the colour
    ];
    // command, offset: forget what is cached, read, write, flush, stop the motor.
    for (command, at) in [(5, 0), (2, r), (3, w), (4, 0), (9, 0)] {
        let length = if command == 2 || command == 3 { 512 } else { 0 };
        code.extend([
            0x224D, // move.l a5,a1
            0x337C,
            command,
            28, // move.w #command,28(a1)
            0x237C,
            0,
            length,
            36, // move.l #length,36(a1)
            0x234B,
            40, // move.l a3,40(a1)
            0x237C,
            (at >> 16) as u16,
            at as u16,
            44, // move.l #offset,44(a1)
            0x4EAE,
            0xFE38, // jsr DoIO(a6)
        ]);
    }
    code.extend([0x33FC, 0x00F0, 0x00DF, 0xF180, 0x60F6]); // move.w #$0f0,$dff180 ; bra.s
    let mut image = vec![0u8; 901_120];
    image[..4].copy_from_slice(b"DOS\0");
    let code = words(&code);
    image[12..12 + code.len()].copy_from_slice(&code);
    let mut sum = 0u32;
    for long in image[..1024].as_chunks::<4>().0 {
        let (total, carry) = sum.overflowing_add(u32::from_be_bytes(*long));
        sum = total + u32::from(carry);
    }
    image[4..8].copy_from_slice(&(!sum).to_be_bytes());
    let path = dir.join("disk.adf");
    fs::write(&path, image).unwrap();
    path
}

/// `\AUTO\` program: `Crawcin`, then `Floprd` and `Flopwr`.
fn st_floppy(dir: &Path) -> PathBuf {
    let mut code = vec![0x3F3C, 7, 0x4E41, 0x548F]; // move.w #7,-(sp) ; trap #1 ; addq.l #2,sp
    let mut buffer_at = Vec::new();
    for (function, cylinder) in [(8, READ), (9, WRITTEN)] {
        // Sectors, side, cylinder, first sector, drive.
        for value in [1, 0, cylinder, 1, 0] {
            code.extend([0x3F3C, value]);
        }
        code.extend([0x42A7, 0x487A]); // clr.l -(sp) ; pea buffer(pc)
        buffer_at.push(code.len());
        code.extend([0, 0x3F3C, function, 0x4E4E, 0x4FEF, 20]); // ... ; trap #14 ; lea 20(sp),sp
    }
    code.push(0x60FE); // bra.s *
    let end = code.len();
    for at in buffer_at {
        code[at] = ((end - at) * 2) as u16;
    }
    let mut text = words(&code);
    text.extend([0; 512]);
    let mut program = vec![0x60, 0x1A];
    program.extend((text.len() as u32).to_be_bytes());
    program.extend([0; 22]);
    program.extend(text);
    program.extend([0; 4]);
    let (source, path) = (dir.join("GO.prg"), dir.join("disk.st"));
    fs::write(&source, program).unwrap();
    let status = Command::new("python3")
        .arg("-I")
        .arg(root().join("tests").join("tools").join("mkst.py"))
        .args([&path, &source])
        .status()
        .expect("python3 is needed to run mkst.py");
    assert!(status.success(), "mkst.py failed");
    path
}

impl Bench {
    fn core_path(&self) -> PathBuf {
        let name = format!("{}_libretro.so", self.core);
        require(root().join("tests").join("cores").join(name))
    }

    fn load(&self, image: &Path, data: &Path) -> Emulator {
        // puae uses `sinf` without linking libm: see `amiga_puae.rs`.
        assert!(std::hint::black_box(0.5f32).sin() > 0.0);
        let system = data.join("system");
        fs::create_dir_all(&system).unwrap();
        if let Machine::AtariSt = self.machine {
            let tos = root()
                .join("tests")
                .join("roms")
                .join("system")
                .join("tos.img");
            fs::copy(require(tos), system.join("tos.img")).unwrap();
        }
        let options = EmulatorOptions {
            system_dir: system,
            save_dir: data.join("saves"),
            state_dir: data.join("states"),
            cache_dir: data.join("cache"),
            core_variables: self
                .options
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            ..EmulatorOptions::default()
        };
        Emulator::load_content(&self.core_path(), spec(image), options).expect("load")
    }

    fn sector(&self, image: &Path, cylinder: u16) -> String {
        let bytes = fs::read(image).unwrap();
        let at = self.machine.offset(cylinder);
        let text = &bytes[at..at + 512];
        let end = text.iter().position(|b| *b == 0).unwrap_or(text.len());
        String::from_utf8_lossy(&text[..end]).into_owned()
    }

    fn mark(&self, image: &Path, text: &str) {
        let mut bytes = fs::read(image).unwrap();
        let at = self.machine.offset(READ);
        bytes[at..at + 512].fill(0);
        bytes[at..at + text.len()].copy_from_slice(text.as_bytes());
        fs::write(image, bytes).unwrap();
    }
}

fn spec(image: &Path) -> ContentSpec {
    let (set, rules) = set(image);
    ContentSpec::Media { set, rules }
}

fn set(image: &Path) -> (MediaSet, MediaRules) {
    let set = MediaSet {
        name: "Game".into(),
        images: vec![image.to_path_buf()],
        playlist: None,
        launch: None,
    };
    (set, MediaRules::new(MediaPolicy::WorkingCopy))
}

fn run(emu: &mut Emulator, input: &mut dyn InputBackend, frames: u64) {
    let mut audio = CollectSink::default();
    for _ in 0..frames {
        emu.run_frame(input, &mut audio).expect("run_frame");
    }
}

fn contains(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

/// What happened to one file: marker read by the program and written back, if it wrote there.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    /// Sector written in the copy of the session.
    session_copy: String,
    /// Same in the file now at the path of the first session, if any.
    old_path: Option<String>,
    /// That file is no longer what it was before the state was loaded.
    old_changed: bool,
}

#[derive(Clone, Copy)]
struct Case {
    /// The program has already written when the state is saved.
    written_before: bool,
    old: bool,
    after: After,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    /// No state: checks that the program does its work.
    Boot,
    Restore,
    /// The disk of the session is inserted again through the disk control.
    RestoreAndReinsert,
}

/// A state is saved while the program waits, with the floppy in `Game.disks`. The same copy is then found in
/// `Game (2).disks` (`old`: the copy of another game has taken `Game.disks`; otherwise nothing is there), the state is
/// loaded (`after`) and the program goes on.
fn moved_copy(bench: &Bench, tag: &str, case: Case) -> Outcome {
    let Case {
        written_before,
        old,
        after,
    } = case;
    let dir = root()
        .join("target")
        .join("test-output")
        .join("disk-paths")
        .join(format!("{}-{tag}", bench.core));
    let _ = fs::remove_dir_all(&dir);
    let data = dir.join("data");
    fs::create_dir_all(dir.join("other")).unwrap();
    let image = bench.machine.floppy(&dir);
    bench.mark(&image, FIRST);

    let mut emu = bench.load(&image, &data);
    let first = emu.work_dir().unwrap();
    assert!(first.ends_with("Game.disks"), "{}", first.display());
    let name = image.file_name().unwrap();
    run(&mut emu, &mut NullInput, bench.boot);
    if written_before {
        let mut go = bench.machine.go(emu.frame_count());
        run(&mut emu, &mut go, 400);
    }
    emu.frame().write_png(&dir.join("waiting.png")).unwrap();
    let state = emu.serialize_state().expect("state");
    drop(emu);
    let written = bench.sector(&first.join(name), WRITTEN);
    assert_eq!(!written.is_empty(), written_before, "{written}");
    eprintln!(
        "{} {tag}: state of {} bytes; full path in it: {}, `Game.disks`: {}, file name: {}, floppy content: {}",
        bench.core,
        state.len(),
        contains(&state, &first.join(name).to_string_lossy()),
        contains(&state, "Game.disks"),
        contains(&state, &name.to_string_lossy()),
        contains(&state, FIRST),
    );

    let second = first.with_file_name("Game (2).disks");
    fs::rename(&first, &second).unwrap();
    bench.mark(&second.join(name), SECOND);
    if old {
        let other = dir.join("other").join(name);
        fs::copy(&image, &other).unwrap();
        bench.mark(&other, OTHER);
        let (set, rules) = set(&other);
        let exts = ["adf".to_owned(), "st".to_owned()];
        let made = prepare_media(&set, &rules, &exts, first.parent().unwrap()).unwrap();
        assert_eq!(made.work_dir.as_deref(), Some(first.as_path()));
    }

    let before = fs::read(first.join(name)).ok();

    let mut emu = bench.load(&image, &data);
    assert_eq!(emu.work_dir().as_deref(), Some(second.as_path()));
    if after == After::Boot {
        run(&mut emu, &mut NullInput, bench.boot);
    } else {
        run(&mut emu, &mut NullInput, 30);
        emu.unserialize_state(&state).expect("restore");
    }
    if after == After::RestoreAndReinsert {
        run(&mut emu, &mut NullInput, 10);
        let mut disks = emu.disks().unwrap();
        disks.insert(0).expect("insert");
    }
    run(&mut emu, &mut NullInput, 10);
    let mut go = bench.machine.go(emu.frame_count());
    run(&mut emu, &mut go, 400);
    emu.frame().write_png(&dir.join("done.png")).unwrap();
    for slot in emu.disks().unwrap().slots() {
        eprintln!("{} {tag}: slot {slot:?}", bench.core);
    }
    drop(emu);
    let outcome = Outcome {
        session_copy: bench.sector(&second.join(name), WRITTEN),
        old_path: first
            .join(name)
            .is_file()
            .then(|| bench.sector(&first.join(name), WRITTEN)),
        old_changed: before != fs::read(first.join(name)).ok(),
    };
    eprintln!("{} {tag}: {outcome:?}", bench.core);
    outcome
}

/// What is in the state and on the disk is printed; what the design relies on is asserted by the callers.
fn observe(bench: &Bench) -> [Outcome; 6] {
    let _guard = lock();
    let case = |tag, written_before, old, after| {
        moved_copy(
            bench,
            tag,
            Case {
                written_before,
                old,
                after,
            },
        )
    };
    let plain = case("no-state", false, false, After::Boot);
    assert_eq!(plain.session_copy, SECOND, "the program works");
    [
        case("gone", false, false, After::Restore),
        case("taken", false, true, After::Restore),
        case("gone-reinsert", false, false, After::RestoreAndReinsert),
        case("taken-reinsert", false, true, After::RestoreAndReinsert),
        case("written-taken", true, true, After::Restore),
        case(
            "written-taken-reinsert",
            true,
            true,
            After::RestoreAndReinsert,
        ),
    ]
}

/// The state holds the path. A file still there is used, whoever it belongs to; otherwise the floppy of the session.
fn follows_the_recorded_path(bench: &Bench) {
    let [gone, taken, gone_again, taken_again, _, written_again] = observe(bench);
    assert_eq!(gone.session_copy, SECOND);
    assert_eq!(taken.session_copy, "");
    assert_eq!(taken.old_path.as_deref(), Some(OTHER));
    assert_eq!(gone_again.session_copy, SECOND);
    assert_eq!(taken_again.session_copy, SECOND);
    assert!(!taken_again.old_changed && !written_again.old_changed);
}

#[test]
#[ignore = "needs puae: scripts/fetch-test-assets.sh"]
fn puae() {
    follows_the_recorded_path(&PUAE);
}

#[test]
#[ignore = "needs puae2021: scripts/fetch-test-assets.sh"]
fn puae2021() {
    follows_the_recorded_path(&PUAE_2021);
}

/// The (compressed) state holds the path and the whole floppy, which goes to that path whatever is there.
#[test]
#[ignore = "needs hatari and EmuTOS: scripts/fetch-test-assets.sh"]
fn hatari() {
    let [gone, taken, gone_again, taken_again, _, written_again] = observe(&HATARI);
    assert_eq!((gone.session_copy.as_str(), gone.old_path), ("", None));
    assert_eq!(taken.session_copy, "");
    assert_eq!(taken.old_path.as_deref(), Some(FIRST));
    assert_eq!(gone_again.session_copy, SECOND);
    assert_eq!(taken_again.session_copy, SECOND);
    assert!(!taken_again.old_changed);
    // Ejecting the floppy of the state writes it first: inserting the right one again does not protect the other game.
    assert_eq!(written_again.old_path.as_deref(), Some(FIRST));
    assert!(written_again.old_changed);
}
