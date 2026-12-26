//! Fuzz of the bzip2 decoder through the reader (ADR 0027): a panic inside it aborts the process, whatever
//! `catch_unwind` does. The cases run in a child process, this test binary again; the parent reads in a file which
//! case was running when the child died. To do again at each version of `sevenz-rust2` or `libbz2-rs-sys`:
//!
//! `cargo test -p emu-library --lib bzip2_fuzz -- --ignored --nocapture`
//!
//! `EMU_BZIP2_FUZZ_CASES`: number of cases; `EMU_BZIP2_FUZZ_FIRST`: seed of the first one (a failure gives its seed:
//! run it alone with one case).

use std::cell::Cell;
use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use super::sevenz::{self, Method, RawArchive};
use super::test_dir::TestDir;
use super::*;

const DEFAULT_CASES: u64 = 45_000;
/// Without a new case for that long, the child is stuck.
const STUCK: Duration = Duration::from_secs(60);
const TEST: &str = "archive::tests::bzip2_fuzz::damaged_bzip2_never_stops_the_process";

const CASES: &str = "EMU_BZIP2_FUZZ_CASES";
const FIRST: &str = "EMU_BZIP2_FUZZ_FIRST";
/// Set for the child only: its state file, and the case where it must fail (`<seed> <how>`).
const STATE: &str = "EMU_BZIP2_FUZZ_STATE";
const WITNESS: &str = "EMU_BZIP2_FUZZ_WITNESS";

/// Seed of the running case, then how many cases: ran, called bzip2 for the header, for the data, were listed,
/// were read to the end without an error.
type State = [u64; 6];

fn env_number(name: &str) -> Option<u64> {
    std::env::var(name).ok().map(|v| v.parse().unwrap())
}

#[test]
#[ignore = "about a minute; see the head of the file"]
fn damaged_bzip2_never_stops_the_process() {
    let first = env_number(FIRST).unwrap_or(0);
    let cases = env_number(CASES).unwrap_or(DEFAULT_CASES);
    if let Some(state) = std::env::var_os(STATE) {
        return child(Path::new(&state), first, cases);
    }
    let start = Instant::now();
    let [_, ran, header, data, listed, read] =
        run(first, cases, None).unwrap_or_else(|failure| panic!("{failure}"));
    println!(
        "{ran} cases in {:?}: bzip2 called for {header} headers and {data} contents, {listed} listed, {read} read \
         without an error",
        start.elapsed()
    );
    if cases >= 1000 {
        assert!(
            header > cases / 10 && data > cases / 10,
            "bzip2 is hardly reached"
        );
    }
}

/// The parent sees each way to die, and names the case.
#[test]
fn a_dying_child_is_detected_with_its_seed() {
    // The four children at once: each has its own folder.
    std::thread::scope(|scope| {
        scope.spawn(|| assert_eq!(run(7, 5, None).unwrap()[..2], [11, 5]));
        for how in ["extern-c", "abort", "panic"] {
            scope.spawn(move || {
                let failure = run(7, 5, Some(&format!("9 {how}"))).unwrap_err();
                assert!(failure.contains("seed 9:"), "{how}: {failure}");
                println!("{how}: {}", failure.lines().next().unwrap());
            });
        }
    });
}

/// Runs the cases in a child; `Err` says which one stopped it.
fn run(first: u64, cases: u64, witness: Option<&str>) -> Result<State, String> {
    let dir = TestDir::new();
    let (state_path, log_path) = (dir.path().join("state"), dir.path().join("log"));
    std::fs::write(&state_path, [0; size_of::<State>()]).unwrap();
    let log = File::create(&log_path).unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([TEST, "--exact", "--ignored", "--nocapture"])
        // Where a core file goes.
        .current_dir(dir.path())
        .env(STATE, &state_path)
        .env(FIRST, first.to_string())
        .env(CASES, cases.to_string())
        .stdin(Stdio::null())
        .stdout(log.try_clone().unwrap())
        .stderr(log);
    match witness {
        Some(w) => command.env(WITNESS, w),
        None => command.env_remove(WITNESS),
    };
    let mut child = command.spawn().unwrap();
    let mut last = (read_state(&state_path), Instant::now());
    let (success, end) = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break (status.success(), status.to_string());
        }
        let state = read_state(&state_path);
        if state != last.0 {
            last = (state, Instant::now());
        } else if last.1.elapsed() > STUCK {
            child.kill().unwrap();
            child.wait().unwrap();
            break (false, "stuck".to_owned());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let state = read_state(&state_path);
    // The count too: a child that ran no test at all succeeds.
    if success && state[1] == cases {
        return Ok(state);
    }
    let log = std::fs::read_to_string(&log_path).unwrap_or_default();
    Err(format!("bzip2 fuzz, seed {}: {end}\n{log}", state[0]))
}

fn read_state(path: &Path) -> State {
    let bytes = std::fs::read(path).unwrap();
    std::array::from_fn(|i| u64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap()))
}

fn write_state(file: &mut File, state: &State) {
    let bytes: Vec<u8> = state.iter().flat_map(|v| v.to_le_bytes()).collect();
    file.seek(SeekFrom::Start(0)).unwrap();
    file.write_all(&bytes).unwrap();
}

thread_local! {
    static PANICKED: Cell<bool> = const { Cell::new(false) };
}

extern "C" fn panics_like_libbz2() {
    panic!("witness");
}

fn child(state_path: &Path, first: u64, cases: u64) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        PANICKED.set(true);
        previous(info);
    }));
    let witness = std::env::var(WITNESS).ok();
    let dir = TestDir::new();
    let path = dir.path().join("case.7z");
    let mut file = File::options().write(true).open(state_path).unwrap();
    let sources = sources();
    let mut state: State = [0; 6];
    for seed in first..first + cases {
        state[0] = seed;
        write_state(&mut file, &state);
        if let Some(how) = witness
            .as_ref()
            .and_then(|w| w.strip_prefix(&format!("{seed} ")))
        {
            match how {
                "extern-c" => panics_like_libbz2(),
                "abort" => std::process::abort(),
                _ => drop(catch_unwind(|| panic!("witness"))),
            }
        }
        let source = &sources[(seed % sources.len() as u64) as usize];
        // Now and then the plain part of the header too: sizes, positions, coders.
        let bytes = if (seed / sources.len() as u64).is_multiple_of(8) {
            sevenz::mutated(source, seed)
        } else {
            sevenz::mutated_data(source, seed)
        };
        std::fs::write(&path, &bytes).unwrap();
        for (total, hit) in state[2..].iter_mut().zip(case(&path, &bytes)) {
            *total += u64::from(hit);
        }
        // The reader catches it, but it is a defect all the same.
        assert!(!PANICKED.get(), "seed {seed}: panic");
        state[1] += 1;
    }
    write_state(&mut file, &state);
}

/// Every shape bzip2 has in a `.7z`, with contents that use its different paths: runs, a few symbols, noise over
/// several Huffman tables, more than a block of 900 kB.
fn sources() -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = sevenz::corpus()
        .into_iter()
        .filter(|(name, _)| name.to_lowercase().contains("bzip2"))
        .map(|(_, bytes)| bytes)
        .collect();
    assert_eq!(
        out.len(),
        4,
        "two solidities, a plain and a compressed header"
    );
    let mut x = 1u32;
    let mut noise = |len: usize, mask: u32| -> Vec<u8> {
        (0..len)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((x >> 24) & mask) as u8
            })
            .collect()
    };
    let contents = [
        vec![0; 100_000],
        noise(20_000, 0xFF),
        noise(20_000, 0x03),
        b"synthetic content ".repeat(3000),
        vec![7; 1_000_000],
    ];
    for content in &contents {
        out.push(sevenz::write(
            Method::Bzip2,
            true,
            &[("a.nes", content)],
            &[],
        ));
    }
    for (count, name_len) in [(1, 8), (50, 40), (400, 100)] {
        out.push(sevenz::bzip2_header(sevenz::many_entries(count, name_len)).build());
    }
    // Both.
    let (coder, packed) = sevenz::compress(Method::Bzip2, &contents[3]);
    let folder = sevenz::Folder::chain(vec![coder], packed, contents[3].len() as u64, 1);
    let both = RawArchive::single("a.nes", &contents[3], folder);
    out.push(sevenz::bzip2_header(both).build());
    out
}

fn is_bzip2(coder: &Coder) -> bool {
    coder.encoder_method_id() == EncoderMethod::ID_BZIP2
}

/// Lists, then reads every entry: `[bzip2 called for the header, for a content, listed, read without an error]`.
fn case(path: &Path, bytes: &[u8]) -> [bool; 4] {
    let header = sevenz::header_range(bytes);
    let start = header.as_ref().map_or(0, |h| h.start as u64);
    test_point::PACKED.replace(sevenz::PACKED_START as u64..start);
    test_point::PACKED_READS.set(0);
    let cancel = AtomicBool::new(false);
    let opened = ArchiveReader::open(path, Format::SevenZ, 0, &cancel);
    // While listing, only the decoder of a compressed header reads there.
    let id = EncoderMethod::ID_BZIP2;
    let declares_bzip2 = header.is_some_and(|h| bytes[h].windows(id.len()).any(|w| w == id));
    let in_header = declares_bzip2 && test_point::PACKED_READS.get() > 0;
    let Ok(mut reader) = opened else {
        return [in_header, false, false, false];
    };
    let Inner::SevenZ {
        archive, blocks, ..
    } = &reader.inner
    else {
        unreachable!()
    };
    let entries: Vec<usize> = (0..blocks.len())
        .filter(|&i| blocks[i].is_some_and(|b| archive.blocks[b].coders.iter().any(is_bzip2)))
        .collect();
    let mut in_data = false;
    let mut clean = !entries.is_empty();
    for index in entries {
        test_point::PACKED_READS.set(0);
        clean &= reader
            .read_entry(index, None, |r| io::copy(r, &mut io::sink()))
            .is_ok();
        in_data |= test_point::PACKED_READS.get() > 0;
    }
    [in_header, in_data, true, clean]
}
