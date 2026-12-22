//! What cannot be reached from outside: a panic of the dependency, and a cancellation between two given reads.

use super::*;
use crate::hash_reader;

#[path = "../../../../tests/support/sevenz.rs"]
pub(crate) mod sevenz;

use sevenz::Method;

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
    _tmp: tempfile::TempDir,
    path: std::path::PathBuf,
    wanted: Vec<u8>,
}

/// One block: 1 MiB to walk through, then the wanted entry (256 KiB), then more that must never be read.
fn solid() -> Solid {
    let tmp = tempfile::tempdir().unwrap();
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
