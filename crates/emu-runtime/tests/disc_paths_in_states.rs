//! Ticket #22 (8.1.1, step 1): may an extracted CD be evicted while a savestate of the game exists? With every CD core,
//! a state saved in game is loaded again after the CD folder has been deleted and made again at the same path (new
//! files, newer dates), and compared with a control where the CD was never removed. For information, the CD is also
//! moved elsewhere, and a different disc ("decoy") is left at the recorded path to see whether the core goes back there.
//!
//! No commercial content and no real BIOS: the discs are generated and driven by tiny programs written here (synthetic
//! Mega CD BIOS, PlayStation PS-EXE, synthetic 3DO ROM) which keep reading numbered sectors into RAM, plus CD audio
//! made of noise on Mega CD. A sector number higher than the one in the state can only come from the files on disk.
//!
//! All tests are `#[ignore]`: run `scripts/fetch-test-assets.sh --with-6.0 --with-7.0` then
//! `cargo test -p emu-runtime --test disc_paths_in_states -- --ignored --nocapture --test-threads=1`.

#![cfg(target_os = "linux")]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime};

use emu_runtime::{CollectSink, ContentSpec, Emulator, EmulatorOptions, MemoryKind, NullInput};

/// One libretro core per process (ADR 0008): tests must not overlap.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    fs::canonicalize(root).unwrap()
}

fn core_path(core: &str) -> PathBuf {
    let path = root()
        .join("tests")
        .join("cores")
        .join(format!("{core}_libretro.so"));
    assert!(
        path.is_file(),
        "missing test asset {}: lancer scripts/fetch-test-assets.sh --with-6.0 --with-7.0",
        path.display()
    );
    path
}

fn mkcd(args: &[&str]) {
    let status = Command::new("python3")
        .arg("-I")
        .arg(root().join("tests").join("tools").join("mkcd.py"))
        .args(args)
        .status()
        .expect("python3 is needed to run mkcd.py");
    assert!(status.success(), "mkcd.py {args:?} failed");
}

// ---- Sectors ------------------------------------------------------------------------------------------------

const DISC: &str = "DISC";
const DECOY: &str = "DECO";

/// 2048 bytes of user data starting with the marker looked for in the machine's memory.
fn marked_sector(tag: &str, number: u32) -> Vec<u8> {
    let mut data = format!("EMUR{tag}{number:08}MARK").into_bytes();
    data.resize(2048, 0x20);
    data
}

fn bcd(n: u32) -> u8 {
    ((n / 10) << 4 | (n % 10)) as u8
}

fn edc(data: &[u8]) -> u32 {
    data.iter().fold(0u32, |mut crc, byte| {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ if crc & 1 != 0 { 0xD801_8001 } else { 0 };
        }
        crc
    })
}

/// One raw 2352-byte sector, MODE1 or MODE2 form 1 (ECC left at zero, as `mkcd.py` does).
fn raw_sector(mode: u8, lba: u32, user: &[u8]) -> Vec<u8> {
    let msf = lba + 150;
    let mut s = vec![0u8];
    s.extend([0xFF; 10]);
    s.push(0);
    s.extend([bcd(msf / 4500), bcd(msf / 75 % 60), bcd(msf % 75), mode]);
    if mode == 2 {
        s.extend([0, 0, 8, 0, 0, 0, 8, 0]);
        s.extend_from_slice(user);
        let crc = edc(&s[16..]);
        s.extend(crc.to_le_bytes());
    } else {
        s.extend_from_slice(user);
        let crc = edc(&s);
        s.extend(crc.to_le_bytes());
    }
    s.resize(2352, 0);
    s
}

/// Numbers of the sectors of disc `tag` found in `memory`, whatever the byte order the core keeps it in.
fn sectors_in(memory: &[u8], tag: &str) -> BTreeSet<u32> {
    let prefix = format!("EMUR{tag}").into_bytes();
    let mut found = BTreeSet::new();
    for swap in [0usize, 1, 3] {
        let mut bytes = memory.to_vec();
        if swap != 0 {
            for chunk in bytes.chunks_exact_mut(swap + 1) {
                chunk.reverse();
            }
        }
        for window in bytes.windows(20) {
            // First byte alone first: these tests are built without optimisation and scan megabytes.
            if window[0] == b'E'
                && window.starts_with(&prefix)
                && &window[16..] == b"MARK"
                && let Ok(Ok(n)) = std::str::from_utf8(&window[8..16]).map(str::parse)
            {
                found.insert(n);
            }
        }
    }
    found
}

// ---- Mega CD / 32X CD ---------------------------------------------------------------------------------------

fn be(code: &[u16]) -> Vec<u8> {
    code.iter().flat_map(|w| w.to_be_bytes()).collect()
}

/// `move.b #value,address.l` (68000).
fn move_b(value: u8, address: u32) -> [u16; 4] {
    [
        0x13FC,
        u16::from(value),
        (address >> 16) as u16,
        address as u16,
    ]
}

/// `move.w #value,address.l` (68000).
fn move_w(value: u16, address: u32) -> [u16; 4] {
    [0x33FC, value, (address >> 16) as u16, address as u16]
}

/// Program of the Sub-CPU: CDC decoder on, CDD "play" from 00:02:00 (start of the data track, then the audio track).
fn sub_program() -> Vec<u8> {
    let mut code = vec![0x46FC, 0x2700]; // move.w #$2700,sr
    code.extend(move_b(0x04, 0x00FF_8037)); // CDD communication on
    code.extend(move_b(0x0A, 0x00FF_8005)); // CDC register CTRL0
    code.extend(move_b(0x84, 0x00FF_8007)); // decoder on, write to buffer RAM
    code.extend(move_w(0x0300, 0x00FF_8042)); // play
    code.extend(move_w(0x0000, 0x00FF_8044)); // minutes
    code.extend(move_w(0x0002, 0x00FF_8046)); // seconds
    code.extend(move_w(0x0000, 0x00FF_8048)); // frames
    code.extend(move_w(0x0000, 0x00FF_804A)); // checksum: runs the command
    code.push(0x60FE); // bra.s *
    let mut image = vec![0u8; 0x200];
    image[..4].copy_from_slice(&0x6000u32.to_be_bytes());
    for vector in 1..64 {
        image[vector * 4..vector * 4 + 4].copy_from_slice(&0x200u32.to_be_bytes());
    }
    image.extend(be(&code));
    image
}

/// Synthetic BIOS: loads `sub_program` into PRG-RAM, starts the Sub-CPU, then loops (from work RAM, after switching
/// the 32X on when asked).
fn segacd_bios(enable_32x: bool) -> Vec<u8> {
    const AT: usize = 0x200;
    let sub = sub_program();
    let mut tail = Vec::new();
    if enable_32x {
        tail.extend(move_b(0x01, 0x00A1_5101));
    }
    tail.push(0x60FE);

    let mut code: Vec<u16> = Vec::new();
    code.extend(move_b(0x02, 0x00A1_2001)); // hold the Sub-CPU bus
    code.extend(move_b(0x00, 0x00A1_2002)); // no write protection
    // lea table(pc),a0 ; lea dest,a1 ; move.w #n-1,d0 ; move.w (a0)+,(a1)+ ; dbra d0
    let copy = |code: &mut Vec<u16>, dest: u32, words: usize| {
        let lea_at = code.len() + 1;
        code.extend([0x41FA, 0, 0x43F9, (dest >> 16) as u16, dest as u16]);
        code.extend([0x303C, words as u16 - 1, 0x32D8, 0x51C8, 0xFFFC]);
        lea_at
    };
    let sub_lea = copy(&mut code, 0x0002_0000, sub.len() / 2);
    let tail_lea = copy(&mut code, 0x00FF_0000, tail.len());
    code.extend(move_b(0x01, 0x00A1_2001)); // release reset and bus
    code.extend([0x4EF9, 0x00FF, 0x0000]); // jmp $FF0000
    code[sub_lea] = ((code.len() - sub_lea) * 2) as u16;
    code.extend(
        sub.as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_be_bytes(*b)),
    );
    code[tail_lea] = ((code.len() - tail_lea) * 2) as u16;
    code.extend(tail);

    let mut rom = vec![0u8; 0x20000];
    rom[..4].copy_from_slice(&0x00FF_8000u32.to_be_bytes());
    for vector in 1..64 {
        rom[vector * 4..vector * 4 + 4].copy_from_slice(&(AT as u32).to_be_bytes());
    }
    let code = be(&code);
    rom[AT..AT + code.len()].copy_from_slice(&code);
    rom
}

/// Data track of marked sectors (the first one is the Sega CD header of `mkcd.py`) and an audio track of noise.
fn segacd_disc(dir: &Path, tag: &str, variant: &str) -> PathBuf {
    const DATA: u32 = 400;
    const AUDIO: usize = 4500 * 2352;
    fs::create_dir_all(dir).unwrap();
    let header_dir = dir.join("header");
    mkcd(&[
        "megacd",
        header_dir.to_str().unwrap(),
        "--name",
        "h",
        "--sector",
        "2048",
        "--data-sectors",
        "1",
        "--audio-tracks",
        "0",
        "--region",
        "U",
        "--variant",
        variant,
    ]);
    let header = fs::read(header_dir.join("h.bin")).unwrap();
    fs::remove_dir_all(&header_dir).unwrap();

    let mut data = raw_sector(1, 0, &header);
    for n in 1..DATA {
        data.extend(raw_sector(1, n, &marked_sector(tag, n)));
    }
    let mut seed: u32 = if tag == DISC {
        0x1234_5678
    } else {
        0x0BAD_5EED
    };
    let mut audio = Vec::with_capacity(AUDIO);
    while audio.len() < AUDIO {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        audio.extend(((seed % 16_000) as i16 - 8_000).to_le_bytes());
    }
    fs::write(dir.join("track1.bin"), data).unwrap();
    fs::write(dir.join("track2.bin"), audio).unwrap();
    let cue = dir.join("Game (USA).cue");
    fs::write(
        &cue,
        "FILE \"track1.bin\" BINARY\r\n  TRACK 01 MODE1/2352\r\n    INDEX 01 00:00:00\r\n\
         FILE \"track2.bin\" BINARY\r\n  TRACK 02 AUDIO\r\n    INDEX 01 00:00:00\r\n",
    )
    .unwrap();
    cue
}

// ---- PlayStation --------------------------------------------------------------------------------------------

/// MIPS I encodings; registers by number.
mod mips {
    pub fn i(op: u32, rs: u32, rt: u32, imm: u16) -> u32 {
        op << 26 | rs << 21 | rt << 16 | u32::from(imm)
    }
    pub const ZERO: u32 = 0;
    pub const T0: u32 = 8;
    pub const T1: u32 = 9;
    pub const T2: u32 = 10;
    pub const T3: u32 = 11;
    pub const CD: u32 = 16;
    pub const N: u32 = 17;
}

/// Program: single speed, `Setloc 00:10:00`, `ReadN`, then one 2048-byte sector after the other into a ring of 32
/// buffers at `0x80100000`. Everything is polled, interrupts off.
fn psx_exe() -> Vec<u8> {
    use mips::*;
    let mut c: Vec<u32> = Vec::new();
    let li = |c: &mut Vec<u32>, rt, v: u16| c.push(i(0x0D, ZERO, rt, v));
    let store = |c: &mut Vec<u32>, port: u16, v: u16| {
        c.push(i(0x0D, ZERO, T0, v));
        c.push(i(0x28, CD, T0, port));
    };
    // Back to a label: branch offset from the delay slot.
    let back = |c: &Vec<u32>, label: usize| (label as i64 - c.len() as i64 - 1) as u16;
    let delay = |c: &mut Vec<u32>| {
        c.push(i(0x0D, ZERO, T2, 0x4000));
        let top = c.len();
        c.push(i(0x09, T2, T2, 0xFFFF));
        let off = back(c, top);
        c.push(i(0x05, T2, ZERO, off));
        c.push(0);
    };
    let wait_int = |c: &mut Vec<u32>, int: u16| {
        store(c, 0, 1);
        li(c, T1, int);
        let top = c.len();
        c.push(i(0x24, CD, T0, 3)); // lbu
        c.push(0); // load delay
        c.push(i(0x0C, T0, T0, 7));
        let off = back(c, top);
        c.push(i(0x05, T0, T1, off));
        c.push(0);
        store(c, 3, 7); // acknowledge
        store(c, 0, 0);
    };
    let command = |c: &mut Vec<u32>, params: &[u16], command: u16| {
        delay(c);
        store(c, 0, 0);
        for p in params {
            store(c, 2, *p);
        }
        store(c, 1, command);
        wait_int(c, 3);
    };

    c.push(0x4080_6000); // mtc0 zero,SR
    c.push(i(0x0F, ZERO, CD, 0x1F80));
    c.push(i(0x0D, CD, CD, 0x1800));
    store(&mut c, 0, 1);
    store(&mut c, 3, 0x5F);
    store(&mut c, 2, 0x1F);
    store(&mut c, 0, 0);
    command(&mut c, &[0x00], 0x0E); // Setmode
    command(&mut c, &[0x00, 0x10, 0x00], 0x02); // Setloc
    command(&mut c, &[], 0x06); // ReadN
    li(&mut c, N, 0);
    let next = c.len();
    wait_int(&mut c, 1);
    store(&mut c, 3, 0x80); // request the sector
    // T3 = 0x80100000 + (N & 31) * 2048
    c.push(i(0x0C, N, T0, 31));
    c.push(T0 << 16 | T0 << 11 | 11 << 6); // sll t0,t0,11
    c.push(i(0x0F, ZERO, T3, 0x8010));
    c.push(T3 << 21 | T0 << 16 | T3 << 11 | 0x21); // addu t3,t3,t0
    li(&mut c, T2, 2048);
    let byte = c.len();
    c.push(i(0x24, CD, T0, 2)); // lbu data
    c.push(0);
    c.push(i(0x28, T3, T0, 0)); // sb
    c.push(i(0x09, T3, T3, 1));
    c.push(i(0x09, T2, T2, 0xFFFF));
    let off = back(&c, byte);
    c.push(i(0x05, T2, ZERO, off));
    c.push(0);
    store(&mut c, 3, 0);
    c.push(i(0x09, N, N, 1));
    c.push(0x0800_0000 | ((0x8001_0000u32 + next as u32 * 4) >> 2 & 0x03FF_FFFF)); // j next
    c.push(0);

    let mut text: Vec<u8> = c.iter().flat_map(|w| w.to_le_bytes()).collect();
    text.resize(2048, 0);
    let mut exe = vec![0u8; 2048];
    exe[..8].copy_from_slice(b"PS-X EXE");
    for (at, value) in [
        (0x10, 0x8001_0000u32),
        (0x18, 0x8001_0000),
        (0x1C, text.len() as u32),
        (0x30, 0x801F_FF00),
    ] {
        exe[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    exe.extend(text);
    exe
}

/// Bootable disc of `mkcd.py`, padded to 00:10:00, then marked sectors.
fn psx_disc(dir: &Path, tag: &str) -> PathBuf {
    const FIRST: u32 = 600;
    fs::create_dir_all(dir).unwrap();
    let exe = dir.join("go.exe");
    fs::write(&exe, psx_exe()).unwrap();
    mkcd(&[
        "psx",
        dir.to_str().unwrap(),
        "--name",
        "Game (USA)",
        "--region",
        "U",
        "--boot",
        exe.to_str().unwrap(),
    ]);
    fs::remove_file(exe).unwrap();
    let bin = dir.join("Game (USA).bin");
    let mut data = fs::read(&bin).unwrap();
    for lba in data.len() as u32 / 2352..FIRST + 12_000 {
        data.extend(raw_sector(2, lba, &marked_sector(tag, lba)));
    }
    fs::write(bin, data).unwrap();
    dir.join("Game (USA).cue")
}

// ---- 3DO ----------------------------------------------------------------------------------------------------

/// Minimal ARM assembler (ARMv3, condition "always" unless said).
#[derive(Default)]
struct Arm(Vec<u32>);

const EQ: u32 = 0x0;
const NE: u32 = 0x1;
const AL: u32 = 0xE;

impl Arm {
    /// 8-bit value rotated right by an even amount.
    fn imm(value: u32) -> u32 {
        (0..16)
            .find_map(|r| {
                let v = value.rotate_left(2 * r);
                (v <= 0xFF).then_some(r << 8 | v)
            })
            .expect("immediate")
    }
    /// Data processing with an immediate: 0 and, 2 sub, 4 add, 8 tst, 10 cmp, 13 mov.
    fn data(&mut self, cond: u32, op: u32, set: u32, rn: u32, rd: u32, value: u32) {
        self.0.push(
            cond << 28 | 1 << 25 | op << 21 | set << 20 | rn << 16 | rd << 12 | Self::imm(value),
        );
    }
    fn mov(&mut self, rd: u32, value: u32) {
        self.data(AL, 13, 0, 0, rd, value);
    }
    fn ldr(&mut self, rd: u32, rn: u32, off: u32) {
        self.0.push(0xE590_0000 | rn << 16 | rd << 12 | off);
    }
    fn str(&mut self, rd: u32, rn: u32, off: u32) {
        self.0.push(0xE580_0000 | rn << 16 | rd << 12 | off);
    }
    fn here(&self) -> usize {
        self.0.len()
    }
    fn branch(&mut self, cond: u32, target: usize) {
        let off = (target as i64 - self.here() as i64 - 2) as u32 & 0x00FF_FFFF;
        self.0.push(cond << 28 | 0x0A00_0000 | off);
    }
}

/// Synthetic 1 MiB system ROM: releases the drive (DIPIR reset), then reads one sector after the other from 00:02:16
/// into a ring of 32 buffers at `0x110000` by programmed I/O.
fn opera_rom() -> Vec<u8> {
    let (clio, poll, status, data) = (0, 0x540, 0x580, 0x5C0);
    let mut a = Arm::default();
    a.0.push(0xE28F_F403); // add pc,pc,#0x03000000: leave the overlay
    a.0.push(0);
    a.mov(clio, 0x0340_0000);
    a.mov(1, 0x0008_0000);
    a.str(1, 1, 0); // first DRAM write: overlay off
    a.mov(2, 0x0010_0000);
    a.ldr(3, 2, 0);
    a.data(AL, 10, 1, 3, 0, 0x5A00_0000); // already reset once?
    let skip = a.here();
    a.0.push(0); // beq main, patched below
    a.mov(3, 0x5A00_0000);
    a.str(3, 2, 0);
    a.mov(3, 0);
    a.str(3, clio, 0x500); // select device 0
    a.mov(3, 0x80);
    a.str(3, clio, poll); // clear "media access"
    a.mov(3, 0x30);
    a.str(3, clio, 0x28); // DIPIR reset: the CPU starts again
    let spin = a.here();
    a.branch(AL, spin);

    let main = a.here();
    a.0[skip] = 0x0A00_0000 | (main - skip - 2) as u32;
    a.mov(3, 0);
    a.str(3, clio, 0x500);
    a.mov(3, 0x80);
    a.str(3, clio, poll);
    let send = |a: &mut Arm, bytes: [u32; 7]| {
        for b in bytes {
            a.mov(3, b);
            a.str(3, clio, status);
        }
    };
    let wait = |a: &mut Arm, bit: u32| {
        let top = a.here();
        a.ldr(3, clio, poll);
        a.data(AL, 8, 1, 3, 0, bit);
        a.branch(EQ, top);
    };
    let drain = |a: &mut Arm| {
        wait(a, 0x10);
        let top = a.here();
        a.ldr(3, clio, status);
        a.ldr(3, clio, poll);
        a.data(AL, 8, 1, 3, 0, 0x10);
        a.branch(NE, top);
    };
    send(&mut a, [0x02, 0, 0, 0, 0, 0, 0]); // spin up
    drain(&mut a);
    for (reg, value) in [(5, 0), (6, 2), (7, 16), (8, 0)] {
        a.mov(reg, value);
    }
    let next = a.here();
    a.mov(3, 0x10); // read one block at r5:r6:r7
    a.str(3, clio, status);
    for reg in [5, 6, 7] {
        a.str(reg, clio, status);
    }
    for b in [0, 0, 1] {
        a.mov(3, b);
        a.str(3, clio, status);
    }
    wait(&mut a, 0x20);
    a.data(AL, 0, 0, 8, 9, 31); // and r9,r8,#31
    a.0.push(0xE1A0_9589); // mov r9,r9,lsl #11
    a.data(AL, 4, 0, 9, 9, 0x0011_0000);
    a.mov(10, 2048);
    let byte = a.here();
    a.ldr(3, clio, data);
    a.0.push(0xE4C9_3001); // strb r3,[r9],#1
    a.data(AL, 2, 1, 10, 10, 1); // subs
    a.branch(NE, byte);
    drain(&mut a);
    a.data(AL, 4, 0, 8, 8, 1);
    a.data(AL, 4, 0, 7, 7, 1);
    a.data(AL, 10, 1, 7, 0, 75);
    a.data(EQ, 13, 0, 0, 7, 0);
    a.data(EQ, 4, 0, 6, 6, 1);
    a.data(AL, 10, 1, 6, 0, 60);
    a.data(EQ, 13, 0, 0, 6, 0);
    a.data(EQ, 4, 0, 5, 5, 1);
    a.branch(AL, next);

    let mut rom: Vec<u8> = a.0.iter().flat_map(|w| w.to_be_bytes()).collect();
    rom.resize(1 << 20, 0);
    rom
}

/// Opera volume header then marked sectors (the sector number is the LBA).
fn opera_disc(dir: &Path, tag: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let mut header = b"\x01ZZZZZ\x01EMURUST3DO".to_vec();
    header.resize(2048, 0);
    let mut data = raw_sector(1, 0, &header);
    for lba in 1..12_000 {
        data.extend(raw_sector(1, lba, &marked_sector(tag, lba)));
    }
    fs::write(dir.join("game.bin"), data).unwrap();
    let cue = dir.join("Game (USA).cue");
    fs::write(
        &cue,
        "FILE \"game.bin\" BINARY\r\n  TRACK 01 MODE1/2352\r\n    INDEX 01 00:00:00\r\n",
    )
    .unwrap();
    cue
}

// ---- Bench --------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Machine {
    SegaCd,
    SegaCd32x,
    Psx,
    ThreeDo,
}

struct Bench {
    core: &'static str,
    machine: Machine,
}

/// Checkpoints after a state is loaded.
const CHUNKS: usize = 10;
const CHUNK: u64 = 60;

#[derive(PartialEq)]
struct Replay {
    /// Marked sectors in memory and fingerprint of the image, at each checkpoint.
    checkpoints: Vec<(BTreeSet<u32>, u64)>,
    decoy: BTreeSet<u32>,
    audio: Vec<i16>,
}

impl Replay {
    fn highest(&self) -> u32 {
        let sectors = self.checkpoints.iter().flat_map(|(s, _)| s.iter());
        sectors.copied().max().unwrap_or(0)
    }
}

impl Bench {
    fn disc(&self, dir: &Path, tag: &str) -> PathBuf {
        match self.machine {
            Machine::SegaCd => segacd_disc(dir, tag, "plain"),
            Machine::SegaCd32x => segacd_disc(dir, tag, "32x"),
            Machine::Psx => psx_disc(dir, tag),
            Machine::ThreeDo => opera_disc(dir, tag),
        }
    }

    fn load(&self, cue: &Path, data: &Path) -> Emulator {
        let system = data.join("system");
        fs::create_dir_all(&system).unwrap();
        let mut variables: Vec<(String, String)> = Vec::new();
        match self.machine {
            Machine::SegaCd | Machine::SegaCd32x => {
                let bios = segacd_bios(self.machine == Machine::SegaCd32x);
                fs::write(system.join("bios_CD_U.bin"), bios).unwrap();
            }
            Machine::ThreeDo => {
                fs::write(system.join("panafz1.bin"), opera_rom()).unwrap();
                variables.push(("opera_bios".into(), "panafz1.bin".into()));
            }
            Machine::Psx => {
                variables.push(("swanstation_GPU_Renderer".into(), "Software".into()));
            }
        }
        let options = EmulatorOptions {
            system_dir: system,
            save_dir: data.join("saves"),
            state_dir: data.join("states"),
            cache_dir: data.join("cache"),
            core_variables: variables,
            ..EmulatorOptions::default()
        };
        Emulator::load_content(
            &core_path(self.core),
            ContentSpec::File(cue.to_path_buf()),
            options,
        )
        .unwrap_or_else(|e| panic!("{}: load {}: {e}", self.core, cue.display()))
    }

    fn memory(&self, emu: &mut Emulator) -> Vec<u8> {
        // The Mega CD buffer RAM of the CD controller is only reachable through the state.
        match self.machine {
            Machine::SegaCd | Machine::SegaCd32x => emu.serialize_state().expect("state"),
            Machine::Psx | Machine::ThreeDo => match emu.memory(MemoryKind::SystemRam) {
                Some(ram) => ram.to_vec(),
                None => emu.serialize_state().expect("state"),
            },
        }
    }

    /// Plays until the program has read a good number of sectors, then saves a state.
    fn play_and_save(&self, cue: &Path, data: &Path) -> (Vec<u8>, u32) {
        let mut emu = self.load(cue, data);
        let mut sink = CollectSink::default();
        for _ in 0..200 {
            for _ in 0..30 {
                emu.run_frame(&mut NullInput, &mut sink).expect("run_frame");
            }
            let sectors = sectors_in(&self.memory(&mut emu), DISC);
            let highest = sectors.last().copied().unwrap_or(0);
            let read_enough = match self.machine {
                Machine::SegaCd | Machine::SegaCd32x => highest >= 100,
                Machine::Psx => highest >= 700,
                Machine::ThreeDo => highest >= 116,
            };
            if read_enough {
                let state = emu.serialize_state().expect("state");
                return (state, highest);
            }
        }
        panic!(
            "{}: the CD is never read (highest sector seen: {:?})",
            self.core,
            sectors_in(&self.memory(&mut emu), DISC).last()
        );
    }

    /// New session: a few frames of boot, the state, then checkpoints.
    fn resume(&self, cue: &Path, data: &Path, state: &[u8]) -> Replay {
        let mut emu = self.load(cue, data);
        let mut sink = CollectSink::default();
        for _ in 0..30 {
            emu.run_frame(&mut NullInput, &mut sink).expect("run_frame");
        }
        emu.unserialize_state(state).expect("restore");
        let mut replay = Replay {
            checkpoints: Vec::new(),
            decoy: BTreeSet::new(),
            audio: Vec::new(),
        };
        let mut sink = CollectSink::default();
        for _ in 0..CHUNKS {
            for _ in 0..CHUNK {
                emu.run_frame(&mut NullInput, &mut sink).expect("run_frame");
            }
            let memory = self.memory(&mut emu);
            replay
                .checkpoints
                .push((sectors_in(&memory, DISC), emu.frame().fingerprint()));
            replay.decoy.extend(sectors_in(&memory, DECOY));
        }
        replay.audio = sink.samples;
        replay
    }
}

fn modified(dir: &Path) -> Vec<SystemTime> {
    let mut times: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().modified().unwrap())
        .collect();
    times.sort();
    times
}

fn contains(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

fn describe(label: &str, replay: &Replay, control: &Replay) {
    let loud = replay
        .audio
        .iter()
        .filter(|s| s.unsigned_abs() > 500)
        .count();
    eprintln!(
        "  {label}: highest sector {}, decoy sectors {:?}, loud samples {loud}/{}, same sectors and images as the control: {}, same audio: {}",
        replay.highest(),
        replay.decoy.last(),
        replay.audio.len(),
        replay.checkpoints == control.checkpoints,
        replay.audio == control.audio,
    );
}

fn check(bench: &Bench, tag: &str) {
    let _guard = lock();
    let dir = root()
        .join("target")
        .join("test-output")
        .join("disc-paths")
        .join(tag);
    let _ = fs::remove_dir_all(&dir);
    let data = dir.join("data");
    let here = dir.join("cd").join("Game (USA)");
    let cue = bench.disc(&here, DISC);

    let (state, saved_at) = bench.play_and_save(&cue, &data);
    eprintln!(
        "{tag}: state of {} bytes at sector {saved_at}; CD folder path in it: {}",
        state.len(),
        contains(&state, &here.to_string_lossy()),
    );

    let control = bench.resume(&cue, &data, &state);
    describe("control", &control, &control);
    // The state was taken: one second later the reading is already past it, which a session that had simply gone on
    // booting would not be.
    let first = control.checkpoints[0].0.last().copied().unwrap_or(0);
    eprintln!("  one second after the state is loaded: sector {first}");
    assert!(first > saved_at, "{tag}: the state was not restored");
    // Reading went on after the state: these sectors can only come from the disc.
    assert!(
        control.highest() > saved_at + 50,
        "{tag}: the control does not read the CD again"
    );
    if matches!(bench.machine, Machine::SegaCd | Machine::SegaCd32x) {
        let loud = control.audio.iter().filter(|s| s.unsigned_abs() > 500);
        assert!(loud.count() > 10_000, "{tag}: no CD audio in the control");
    }

    let before = modified(&here);
    fs::remove_dir_all(&here).unwrap();
    assert!(!here.exists());
    thread::sleep(Duration::from_millis(1100));
    let again = bench.disc(&here, DISC);
    assert_eq!(again, cue);
    assert!(modified(&here).iter().min() > before.iter().max());
    let remade = bench.resume(&cue, &data, &state);
    describe("same path, remade", &remade, &control);

    let elsewhere = dir.join("cd").join("Other place");
    let moved = bench.disc(&elsewhere, DISC);
    fs::remove_dir_all(&here).unwrap();
    let other_path = bench.resume(&moved, &data, &state);
    describe("other path, old one gone", &other_path, &control);

    bench.disc(&here, DECOY);
    let decoyed = bench.resume(&moved, &data, &state);
    describe("other path, decoy at the old one", &decoyed, &control);

    assert!(
        remade == control,
        "{tag}: the remade CD does not behave like the one never removed"
    );
}

#[test]
#[ignore = "needs genesis_plus_gx: scripts/fetch-test-assets.sh --with-6.0 --with-7.0"]
fn genesis_plus_gx_mega_cd() {
    let bench = Bench {
        core: "genesis_plus_gx",
        machine: Machine::SegaCd,
    };
    check(&bench, "genesis_plus_gx_mega_cd");
}

#[test]
#[ignore = "needs picodrive: scripts/fetch-test-assets.sh --with-6.0 --with-7.0"]
fn picodrive_32x_cd() {
    let bench = Bench {
        core: "picodrive",
        machine: Machine::SegaCd32x,
    };
    check(&bench, "picodrive_32x_cd");
}

#[test]
#[ignore = "needs picodrive: scripts/fetch-test-assets.sh --with-6.0 --with-7.0"]
fn picodrive_mega_cd() {
    let bench = Bench {
        core: "picodrive",
        machine: Machine::SegaCd,
    };
    check(&bench, "picodrive_mega_cd");
}

#[test]
#[ignore = "needs pcsx_rearmed: scripts/fetch-test-assets.sh --with-6.0 --with-7.0"]
fn pcsx_rearmed() {
    let bench = Bench {
        core: "pcsx_rearmed",
        machine: Machine::Psx,
    };
    check(&bench, "pcsx_rearmed");
}

#[test]
#[ignore = "needs swanstation: scripts/fetch-test-assets.sh --with-6.0 --with-7.0"]
fn swanstation() {
    let bench = Bench {
        core: "swanstation",
        machine: Machine::Psx,
    };
    check(&bench, "swanstation");
}

#[test]
#[ignore = "needs mednafen_psx: scripts/fetch-test-assets.sh --with-6.0 --with-7.0"]
fn mednafen_psx() {
    let bench = Bench {
        core: "mednafen_psx",
        machine: Machine::Psx,
    };
    check(&bench, "mednafen_psx");
}

#[test]
#[ignore = "needs opera: scripts/fetch-test-assets.sh --with-6.0 --with-7.0"]
fn opera() {
    let bench = Bench {
        core: "opera",
        machine: Machine::ThreeDo,
    };
    check(&bench, "opera");
}
