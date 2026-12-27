//! Macintosh, real minivmac core (design v8.6-clavier-souris §8.2): its disk is in one drive only, and only the working
//! copy is written.
//!
//! No file of Apple: the ROM is a few 68k instructions written here. They mount every disk found in a drive, write the
//! letter of the drive on it, read it back and write what was read further on.
//!
//! `#[ignore]`: put the Linux core of the libretro buildbot in `tests/cores/minivmac_libretro.so`, then
//! `cargo test -p emu-runtime --test minivmac_real -- --ignored`.
#![cfg(target_os = "linux")]
// `EnvGuard` calls `std::env::set_var`, which is `unsafe` (edition 2024).
#![allow(unsafe_code)]

#[path = "../../../tests/support/env_guard.rs"]
mod env_guard;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use emu_runtime::{
    AddedRules, ContentSpec, Emulator, EmulatorOptions, MediaPolicy, MediaRules, MediaSet,
    MultiDisc, NullInput, NullSink,
};
use env_guard::EnvGuard;
use test_dir::TestDir;

/// One libretro core per process (ADR 0008), and the environment is shared.
static LOCK: Mutex<()> = Mutex::new(());

const DISK_SIZE: usize = 800 * 1024;
/// Drive `i` writes at `WRITTEN + i`, then at `READ_BACK + i`.
const WRITTEN: usize = 0x1000;
const READ_BACK: usize = 0x1100;

/// Offset of the program in the ROM, clear of what the core patches.
const PROGRAM: u16 = 0x1000;

/// Calls the disk extension of the core (`ExtnDisk_Access`) with command `d0`; the result is in `d0` and the flags.
const CALL: [u16; 16] = [
    0x32BC, 0x5B17, // move.w #kcom_callcheck,(a1)
    0x337C, 0x0001, 0x0002, // move.w #kExtnDisk,2(a1)
    0x3340, 0x0004, // move.w d0,4(a1)
    0x2209, // move.l a1,d1
    0x4841, // swap d1
    0x3481, // move.w d1,(a2)
    0x4841, // swap d1
    0x3541, 0x0002, // move.w d1,2(a2)
    0x3029, 0x0006, // move.w 6(a1),d0
    0x4E75, // rts
];

fn rom() -> Vec<u8> {
    let mut code = CALL.to_vec();
    let entry = PROGRAM + 2 * u16::try_from(code.len()).unwrap();
    // `opcode` with a 16-bit displacement to the word `target` of the program.
    let jump = |code: &mut Vec<u16>, opcode: u16, target: usize| {
        let from = i16::try_from(2 * (code.len() + 1)).unwrap();
        code.push(opcode);
        code.push((i16::try_from(2 * target).unwrap() - from).cast_unsigned());
    };
    let call = |code: &mut Vec<u16>, command: u16| {
        code.push(0x7000 | command); // moveq #command,d0
        jump(code, 0x6100, 0); // bsr
    };
    code.extend([
        0x41F9, 0x50F0, 0x0000, // lea VIA1,a0
        0x117C, 0x0010, 0x0600, // move.b #$10,DDRA(a0)
        0x117C, 0x0000, 0x0200, // move.b #0,ORA(a0): RAM instead of the ROM at 0
        0x45F9, 0x50F0, 0xC000, // lea kExtn_Block_Base,a2
        0x43F8, 0x2000, // lea $2000,a1
    ]);
    let next = code.len();
    call(&mut code, 10); // kCmndDiskNextPendingInsert
    jump(&mut code, 0x6600, next); // bne next
    code.extend([
        0x7400, // moveq #0,d2
        0x3429, 0x0014, // move.w 20(a1),d2: the drive
        0x7641, // moveq #'A',d3
        0xD602, // add.b d2,d3
        0x11C3, 0x3000, // move.b d3,$3000
        0x283C, 0x0000, 0x1000, // move.l #WRITTEN,d4
        0xD882, // add.l d2,d4
        0x2344, 0x0008, // move.l d4,8(a1): the position
        0x7A01, // moveq #1,d5
        0x2345, 0x000C, // move.l d5,12(a1): the length
        0x237C, 0x0000, 0x3000, 0x0010, // move.l #$3000,16(a1): the buffer
    ]);
    call(&mut code, 3); // kCmndDiskWrite
    code.extend([
        0x2345, 0x000C, // move.l d5,12(a1)
        0x237C, 0x0000, 0x3010, 0x0010, // move.l #$3010,16(a1)
    ]);
    call(&mut code, 2); // kCmndDiskRead
    code.extend([
        0x0684, 0x0000, 0x0100, // add.l #READ_BACK-WRITTEN,d4
        0x2344, 0x0008, // move.l d4,8(a1)
        0x2345, 0x000C, // move.l d5,12(a1)
    ]);
    call(&mut code, 3);
    jump(&mut code, 0x6000, next); // bra next

    let mut rom = vec![0; 256 * 1024];
    rom[..4].copy_from_slice(&0x0001_0000u32.to_be_bytes()); // stack
    rom[4..8].copy_from_slice(&(0x4080_0000 + u32::from(entry)).to_be_bytes());
    for (i, word) in code.iter().enumerate() {
        let at = usize::from(PROGRAM) + 2 * i;
        rom[at..at + 2].copy_from_slice(&word.to_be_bytes());
    }
    rom
}

fn core() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/cores/minivmac_libretro.so");
    assert!(path.is_file(), "missing core {}", path.display());
    path
}

/// How many times this process has `file` open.
fn times_open(file: &Path) -> usize {
    fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter(|fd| {
            let link = fd.as_ref().unwrap().path();
            fs::read_link(link).is_ok_and(|target| target == file)
        })
        .count()
}

struct Played {
    times_open: usize,
    /// The drives that wrote, by letter.
    written: String,
    read_back: String,
}

/// `copy`: as an added computer, else the file of the player in place.
fn play(root: &Path, copy: bool) -> Played {
    let data = root.join("data");
    let system = data.join("system");
    fs::create_dir_all(&system).unwrap();
    fs::write(system.join("MacII.ROM"), rom()).unwrap();
    let options = EmulatorOptions {
        system_dir: system,
        save_dir: data.join("saves"),
        cache_dir: data.join("cache"),
        state_dir: data.join("states"),
        assets_dir: data.join("assets"),
        provide_vfs: true,
        ..EmulatorOptions::default()
    };
    let disk = root.join("home").join("Game.dsk");
    let (spec, played) = if copy {
        let set = MediaSet {
            name: "Game".into(),
            images: vec![disk],
            playlist: None,
            launch: None,
        };
        let rules = MediaRules {
            multi_disc: MultiDisc::One { index: 0 },
            added: Some(AddedRules {
                extensions: vec!["dsk".into()],
                disk_images: vec!["dsk".into()],
            }),
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let folder = options.save_dir.join("minivmac").join("Game.disks");
        (ContentSpec::Media { set, rules }, folder.join("Game.dsk"))
    } else {
        (ContentSpec::File(disk.clone()), disk)
    };
    let mut emu = Emulator::load_content(&core(), spec, options).unwrap();
    for _ in 0..30 {
        emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
    }
    let times_open = times_open(&played);
    drop(emu);
    let bytes = fs::read(played).unwrap();
    let letters = |at: usize| {
        let drives = bytes[at..at + 6].iter().filter(|b| **b != 0);
        drives.map(|b| char::from(*b)).collect()
    };
    Played {
        times_open,
        written: letters(WRITTEN),
        read_back: letters(READ_BACK),
    }
}

/// The disk of the player, in a home folder of its own.
fn home(root: &Path) -> (PathBuf, EnvGuard) {
    let home = root.join("home");
    fs::create_dir(&home).unwrap();
    let disk = home.join("Game.dsk");
    fs::write(&disk, vec![0; DISK_SIZE]).unwrap();
    let env = EnvGuard::set(&[("HOME", home.to_str().unwrap())]);
    (disk, env)
}

#[test]
#[ignore = "needs the minivmac core"]
fn the_working_copy_is_in_one_drive_and_the_original_untouched() {
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = TestDir::new();
    let (disk, _env) = home(root.path());
    for session in 1..=2 {
        let played = play(root.path(), true);
        assert_eq!(played.times_open, 1, "session {session}");
        assert_eq!(played.written, "A", "session {session}");
        assert_eq!(played.read_back, "A", "session {session}");
        assert!(fs::read(&disk).unwrap() == vec![0; DISK_SIZE]);
    }
}

/// What the limits are for. If this one fails, the core was corrected and they may not be needed any more.
#[test]
#[ignore = "needs the minivmac core"]
fn without_limits_the_core_writes_from_two_drives() {
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = TestDir::new();
    let (_disk, _env) = home(root.path());
    let played = play(root.path(), false);
    assert_eq!(played.times_open, 2);
    assert_eq!(played.written, "AB");
    assert_eq!(played.read_back, "AB");
}
