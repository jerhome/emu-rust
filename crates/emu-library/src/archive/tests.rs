//! What cannot be reached from outside: a panic of the dependency, and a cancellation between two given reads.

use super::*;
use crate::{Library, LibraryError, ScanOptions, hash_reader};

#[path = "../../../../tests/support/sevenz.rs"]
pub(crate) mod sevenz;
#[path = "../../../../tests/support/test_dir.rs"]
pub(crate) mod test_dir;

mod bzip2_fuzz;

use std::sync::LazyLock;
use std::time::Instant;

use sevenz::Method;
use test_dir::TestDir;

/// Runs `f` with the test points armed at the given counts (0: never); returns its result and the points reached.
fn with_points<T>(cancel_at: u32, panic_at: u32, f: impl FnOnce() -> T) -> (T, u32) {
    test_point::COUNT.set(0);
    test_point::CANCEL_AT.set(cancel_at);
    test_point::PANIC_AT.set(panic_at);
    let result = f();
    test_point::CANCEL_AT.set(0);
    test_point::PANIC_AT.set(0);
    (result, test_point::COUNT.get())
}

struct Solid {
    _tmp: TestDir,
    path: std::path::PathBuf,
    wanted: Vec<u8>,
}

/// One block: 1 MiB to walk through, then the wanted entry (256 KiB), then more that must never be read.
fn solid() -> Solid {
    let tmp = TestDir::new();
    let path = tmp.path().join("a.7z");
    let wanted: Vec<u8> = (0..65_536u32).flat_map(u32::to_le_bytes).collect();
    let (before, after) = (vec![0; 1 << 20], vec![1; 1 << 20]);
    let files = [
        ("before.txt", &before[..]),
        ("wanted.nes", &wanted),
        ("after.txt", &after),
    ];
    std::fs::write(&path, sevenz::write(Method::Lzma2, true, &files, &[])).unwrap();
    Solid {
        _tmp: tmp,
        path,
        wanted,
    }
}

fn read_wanted(s: &Solid, cancel: &AtomicBool) -> Result<u32, Fault> {
    let mut reader = ArchiveReader::open(&s.path, Format::SevenZ, 0, cancel)?;
    let len = reader.entries[1].info.size;
    reader.read_entry(1, None, |r| {
        hash_reader(r, len, None, len)
            .map(|h| h.full.crc32)
            .map_err(io::Error::other)
    })
}

#[test]
fn a_solid_block_is_read_once_up_to_the_wanted_entry() {
    let s = solid();
    let cancel = AtomicBool::new(false);
    let (crc, points) = with_points(0, 0, || read_wanted(&s, &cancel));
    assert_eq!(crc.unwrap(), crc32fast::hash(&s.wanted));
    // Listing, 16 chunks and their end, 4 chunks and their end; a decoder may cut a chunk in two.
    assert!((23..60).contains(&points), "{points}");
}

#[test]
fn a_cancellation_is_seen_at_the_next_chunk() {
    let s = solid();
    // In the entry walked through, then in the wanted one.
    let (_, last) = with_points(0, 0, || read_wanted(&s, &AtomicBool::new(false)));
    for at in [2, 5, last - 1] {
        let cancel = AtomicBool::new(false);
        let (result, points) = with_points(at, 0, || read_wanted(&s, &cancel));
        assert!(result.is_err() && is_cancelled(&cancel), "{at}: {result:?}");
        assert_eq!(points, at);
    }
}

#[test]
fn a_panic_of_the_dependency_condemns_one_archive() {
    let s = solid();
    let cancel = AtomicBool::new(false);
    // While listing, in the entry walked through, in the wanted one.
    for at in [1, 3, 20] {
        let (result, _) = with_points(0, at, || read_wanted(&s, &cancel));
        assert!(matches!(result, Err(Fault::Corrupt)), "{at}: {result:?}");
    }
    assert!(read_wanted(&s, &cancel).is_ok());
}

/// The library indexes with it: never past the end, never on a file without data.
#[test]
fn entries_without_a_block_are_refused() {
    let s = solid();
    let cancel = AtomicBool::new(false);
    let bytes = sevenz::write(Method::Copy, true, &[("a.txt", b"x")], &["dir"]);
    std::fs::write(&s.path, bytes).unwrap();
    let mut reader = ArchiveReader::open(&s.path, Format::SevenZ, 0, &cancel).unwrap();
    for index in [1, 2, 99] {
        let result = reader.read_entry(index, None, |_| Ok(()));
        assert!(matches!(result, Err(Fault::Corrupt)), "{index}: {result:?}");
    }
}

/// Runs `f` with that time to list; the slow archive needs hundreds of milliseconds.
fn with_list_time<T>(time: Duration, f: impl FnOnce() -> T) -> T {
    test_point::LIST_TIME.set(time);
    let result = f();
    test_point::LIST_TIME.set(MAX_7Z_LIST_TIME);
    result
}

const SHORT: Duration = Duration::from_millis(10);
const ENDLESS: Duration = Duration::from_secs(3600);

/// Built once, two tests use it. The long name is cut from 16 to 8 KiB of units: listing it still takes hundreds
/// of milliseconds, far above [`SHORT`].
static SLOW_BYTES: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let mut archive = sevenz::slow_header("a.md", b"synthetic");
    let noise = archive.entries.last_mut().unwrap();
    noise.name.truncate(8 * 1024);
    archive.build()
});

struct Slow {
    _tmp: TestDir,
    roms: std::path::PathBuf,
    path: std::path::PathBuf,
}

fn slow() -> Slow {
    let tmp = TestDir::new();
    let roms = tmp.path().join("roms");
    std::fs::create_dir(&roms).unwrap();
    let path = roms.join("b.7z");
    std::fs::write(&path, &*SLOW_BYTES).unwrap();
    for name in ["a.md", "c.md"] {
        std::fs::write(roms.join(name), name).unwrap();
    }
    Slow {
        _tmp: tmp,
        roms,
        path,
    }
}

fn scan(s: &Slow, cancel: &AtomicBool) -> (Result<crate::ScanReport, LibraryError>, usize) {
    let mut lib = Library::open_in_memory().unwrap();
    let options = ScanOptions {
        roots: vec![s.roms.clone()],
        ..Default::default()
    };
    let result = lib.scan(&options, cancel, &mut |_| {});
    (result, lib.games().unwrap().len())
}

const TOO_LONG: &str = "archive too large: its file list takes too long to read";

#[test]
fn a_list_too_long_to_read_condemns_one_archive() {
    let s = slow();
    let never = AtomicBool::new(false);
    // Nothing else is wrong with it.
    let listed = with_list_time(ENDLESS, || list_entries(&s.path));
    assert_eq!(listed.unwrap()[0].name, "a.md");

    let opened = with_list_time(SHORT, || {
        ArchiveReader::open(&s.path, Format::SevenZ, 0, &never).map(|_| ())
    });
    assert_eq!(opened.unwrap_err().message(), TOO_LONG);
    for listed in [
        with_list_time(SHORT, || list_entries(&s.path).map(|_| ())),
        with_list_time(SHORT, || list_extensions(&s.path).map(|_| ())),
    ] {
        assert!(matches!(listed, Err(ListError::TooLarge)), "{listed:?}");
    }
    let (report, games) = with_list_time(SHORT, || scan(&s, &never));
    let report = report.unwrap();
    assert_eq!(report.errors, [(s.path.clone(), TOO_LONG.to_owned())]);
    assert_eq!(games, 2);
}

/// The time is that of the listing: reading the content afterwards is not limited by it.
#[test]
fn decoding_is_not_limited_by_the_time_to_list() {
    let s = solid();
    let cancel = AtomicBool::new(false);
    let time = Duration::from_secs(1);
    let content = with_list_time(time, || {
        let mut reader = ArchiveReader::open(&s.path, Format::SevenZ, 0, &cancel)?;
        std::thread::sleep(time);
        reader.read_entry(1, None, |r| {
            let mut content = Vec::new();
            r.read_to_end(&mut content).map(|_| content)
        })
    });
    assert_eq!(content.unwrap(), s.wanted);
}

#[test]
fn a_cancellation_reaches_the_listing() {
    let s = slow();
    let later = |f: &dyn Fn(&AtomicBool)| {
        let cancel = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(SHORT);
                cancel.store(true, Ordering::Relaxed);
            });
            f(&cancel);
        });
    };
    with_list_time(ENDLESS, || {
        later(&|cancel| {
            let opened = ArchiveReader::open(&s.path, Format::SevenZ, 0, cancel).map(|_| ());
            assert!(matches!(opened, Err(Fault::Io(_))), "{opened:?}");
        });
        later(&|cancel| {
            let (result, _) = scan(&s, cancel);
            assert!(matches!(result, Err(LibraryError::Cancelled)), "{result:?}");
        });
    });
}

/// Real archives, made by 7-Zip: `EMU_7Z_DIR=<folder> cargo test -p emu-library --lib real_archives -- --ignored
/// --nocapture`. Every entry is decoded to its end, where its CRC32 is checked. The folder is only read.
#[test]
#[ignore = "needs a folder of real archives (EMU_7Z_DIR)"]
fn real_archives_are_listed_and_decoded() {
    let dir = std::path::PathBuf::from(std::env::var_os("EMU_7Z_DIR").expect("EMU_7Z_DIR"));
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| format_of(p) == Some(Format::SevenZ))
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    let cancel = AtomicBool::new(false);
    let mut failures = Vec::new();
    let mut read = 0;
    for path in &paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let start = Instant::now();
        let mut reader = match ArchiveReader::open(path, Format::SevenZ, 0, &cancel) {
            Ok(reader) => reader,
            Err(Fault::TooManyEntries(Some(n))) if n > MAX_7Z_ENTRIES as u64 => {
                println!("{name}: refused, {n} entries");
                continue;
            }
            Err(e) => {
                failures.push(format!("{name}: {} ({:?})", e.message(), start.elapsed()));
                continue;
            }
        };
        let listed = start.elapsed();
        let Inner::SevenZ { archive, .. } = &reader.inner else {
            unreachable!()
        };
        let mut methods: Vec<String> = archive
            .blocks
            .iter()
            .map(|b| {
                b.coders
                    .iter()
                    .map(method_name)
                    .collect::<Vec<_>>()
                    .join("+")
            })
            .collect();
        methods.sort();
        methods.dedup();
        let entries: Vec<_> = reader.entries.iter().map(|e| e.info.clone()).collect();
        let mut bytes = 0;
        // Each read decodes, and checks, the entries before it in its block: with the last one of a solid archive
        // everything is, so a sample is enough for the long lists.
        let step = entries.len().div_ceil(64);
        for (index, entry) in entries.iter().enumerate() {
            let last = index + 1 == entries.len();
            if !entry.is_file || entry.size == 0 || (index % step != 0 && !last) {
                continue;
            }
            let content = reader.read_entry(index, None, |r| {
                let mut crc = crc32fast::Hasher::new();
                let mut buf = vec![0; CHUNK];
                let mut len = 0;
                loop {
                    match r.read(&mut buf)? {
                        0 => return Ok((len, crc.finalize())),
                        n => {
                            crc.update(&buf[..n]);
                            len += n as u64;
                        }
                    }
                }
            });
            match content {
                Ok((len, crc)) if len == entry.size && entry.crc32.is_none_or(|c| c == crc) => {
                    bytes += len;
                    read += 1;
                }
                other => failures.push(format!("{name}, {}: {other:?}", entry.name)),
            }
        }
        println!(
            "{name}: {} entries listed in {listed:?}, {bytes} bytes decoded, {methods:?}",
            entries.len()
        );
    }
    assert!(failures.is_empty(), "{failures:#?}");
    println!("{} archives, {read} entries decoded", paths.len());

    let mut lib = Library::open_in_memory().unwrap();
    let options = ScanOptions {
        roots: vec![dir],
        ..Default::default()
    };
    let report = lib.scan(&options, &cancel, &mut |_| {}).unwrap();
    println!("scan: {} games, errors {:#?}", report.added, report.errors);
}
