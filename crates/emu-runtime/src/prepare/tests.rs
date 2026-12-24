//! The preparation without a core: hostile archives, cancellation, full disk, gate. Runs on every system.

use super::*;
use crate::MAX_7Z_LIST_TIME;
use crate::sevenz::test_point;

#[path = "../../../../tests/support/sevenz.rs"]
mod support;
#[path = "../../../../tests/support/test_dir.rs"]
pub(crate) mod test_dir;

use std::sync::atomic::Ordering;

use support::{Entry, Method, RawArchive};
use test_dir::TestDir;

const DATA: &[u8] = b"synthetic content, no game here";

struct Bench {
    root: TestDir,
    tmp: PathBuf,
    gate: Mutex<()>,
    gate_wait: Option<Duration>,
    cancel: AtomicBool,
}

impl Bench {
    fn new() -> Self {
        let root = TestDir::new();
        Self {
            tmp: root.private_tmp(),
            root,
            gate: Mutex::new(()),
            gate_wait: None,
            cancel: AtomicBool::new(false),
        }
    }

    /// Prepares an archive made of `bytes` for a core that accepts `bin` and `exe`.
    fn prepare(&self, bytes: &[u8]) -> Result<Extracted, ArchiveError> {
        self.prepare_watched(bytes, &mut |_| {})
    }

    fn prepare_watched(
        &self,
        bytes: &[u8],
        progress: &mut dyn FnMut(PrepareProgress<'_>),
    ) -> Result<Extracted, ArchiveError> {
        let path = self.root.path().join("Game.7z");
        fs::write(&path, bytes).unwrap();
        let work = Work {
            temp_root: &self.tmp,
            extensions: &strings(&["bin", "exe"]),
            gate: &self.gate,
            gate_wait: self.gate_wait,
            cancel: &self.cancel,
        };
        match prepare_in(&work, ContentSpec::File(path), progress) {
            Ok(Ready::Extracted(extracted)) => Ok(extracted),
            Ok(Ready::Spec(spec)) => panic!("not extracted: {spec:?}"),
            Err(error) => {
                let text = error.to_string();
                let folder = self.root.path().to_string_lossy();
                assert!(text.starts_with("Game.7z : "), "{text}");
                assert!(!text.contains(&*folder), "{text}");
                assert_eq!(names(&self.tmp), [""; 0], "left after: {text}");
                match error {
                    RuntimeError::Extraction { source, .. } => Err(source),
                    other => panic!("{other}"),
                }
            }
        }
    }

    /// Prepares and gives the file back, alone in its folder with the lock.
    fn read(&self, bytes: &[u8]) -> Result<(String, Vec<u8>), ArchiveError> {
        let extracted = self.prepare(bytes)?;
        let mut expected = vec![".in-use".to_owned(), extracted.name.clone()];
        expected.sort();
        assert_eq!(names(extracted.dir.path()), expected);
        let data = fs::read(extracted.dir.path().join(&extracted.name)).unwrap();
        let name = extracted.name.clone();
        drop(extracted);
        assert_eq!(names(&self.tmp), [""; 0]);
        Ok((name, data))
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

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

/// One block: 512 KiB to walk through, the wanted entry (256 KiB), then more that must never be read.
fn solid() -> (Vec<u8>, Vec<u8>) {
    let wanted: Vec<u8> = (0..65_536u32).flat_map(u32::to_le_bytes).collect();
    let (before, after) = (vec![0; 1 << 19], vec![1; 1 << 20]);
    let files = [
        ("before.txt", &before[..]),
        ("wanted.bin", &wanted),
        ("after.bin", &after),
    ];
    let archive = support::write(Method::Lzma2, true, &files, &[]);
    (archive, wanted)
}

#[test]
fn only_a_cartridge_in_a_7z_the_core_does_not_read_is_prepared() {
    let needs = |name: &str, extensions: &[&str]| {
        needs_preparation(
            &ContentSpec::File(PathBuf::from("roms").join(name)),
            &strings(extensions),
        )
    };
    assert!(needs("Game.7z", &["sfc", "zip"]));
    assert!(needs("Game.7Z", &["sfc"]));
    assert!(!needs("Game.7z", &["sfc", "7Z"]));
    assert!(!needs("Game.7z", &[]));
    assert!(!needs("Game.zip", &["sfc"]));
    assert!(!needs("Game.sfc", &["sfc"]));
    assert!(!needs("Game.7z.001", &["sfc"]));
    // DOS needs the whole archive (#17).
    assert!(!needs("Game.7z", &["zip", "dosz", "exe", "com", "bat"]));
    assert!(!needs_preparation(&ContentSpec::NoGame, &strings(&["sfc"])));
}

#[test]
fn a_prepared_launch_can_change_thread() {
    fn is_send<T: Send>() {}
    is_send::<PreparedLaunch>();
}

#[test]
fn every_method_is_decoded() {
    let bench = Bench::new();
    let data = DATA.repeat(5000);
    let files = [("a.txt", DATA), ("dir/b.bin", &data[..]), ("c.bin", DATA)];
    for method in Method::ALL {
        for solid in [false, true] {
            let bytes = support::write(method, solid, &files, &["dir"]);
            let read = bench.read(&bytes).unwrap();
            assert_eq!(
                read,
                ("b.bin".to_owned(), data.clone()),
                "{method:?} {solid}"
            );
        }
    }
    let (archive, content) = support::bcj2("a.exe");
    assert_eq!(bench.read(&archive.build()).unwrap().1, content);
    let limit = support::declared_dictionary("a.bin", DATA, support::LZMA2_256_MIB);
    assert_eq!(bench.read(&limit.build()).unwrap().1, DATA);
}

/// Same names as `content::entry_file_name` gives to the entries of a `.zip`, always one file in the folder.
#[test]
fn trapped_names_stay_in_the_folder() {
    let bench = Bench::new();
    let long = format!("{}.bin", "é".repeat(300));
    for name in [
        "../../evil.bin",
        "/etc/evil.bin",
        "C:\\Windows\\evil.bin",
        "..\\evil.bin",
        "a:b\u{1}.bin",
        "CON.bin",
        ".bin",
        long.as_str(),
    ] {
        let expected = crate::content::entry_file_name(name.as_bytes()).unwrap();
        let (found, data) = bench
            .read(&RawArchive::stored(&[(name, DATA)]).build())
            .unwrap();
        assert_eq!((found, &data[..]), (expected, DATA), "{name}");
    }
    assert_eq!(names(bench.root.path()), ["Game.7z", "private-tmp"]);
}

#[test]
fn links_folders_and_deletion_marks_are_skipped() {
    let bench = Bench::new();
    for attributes in [
        support::ATTR_UNIX_SYMLINK,
        support::ATTR_WINDOWS_REPARSE_POINT,
    ] {
        let mut a = RawArchive::stored(&[("link.bin", b"/etc/passwd"), ("real.bin", DATA)]);
        a.entries[0].attributes = Some(attributes);
        assert_eq!(bench.read(&a.build()).unwrap().0, "real.bin");
        let alone = support::with_attributes("link.bin", b"/etc/passwd", attributes);
        assert!(matches!(
            bench.read(&alone.build()),
            Err(ArchiveError::NoContent)
        ));
    }
    let mut a = RawArchive::stored(&[("real.bin", DATA)]);
    for kind in [support::Kind::Dir, support::Kind::Anti] {
        a.entries.insert(0, Entry::without_data("x.bin", kind));
    }
    assert_eq!(bench.read(&a.build()).unwrap().0, "real.bin");
}

/// A `.zip` hands an empty entry over as well.
#[test]
fn an_empty_file_is_written() {
    let bench = Bench::new();
    let mut a = RawArchive::stored(&[("a.txt", DATA)]);
    a.entries
        .push(Entry::without_data("empty.bin", support::Kind::EmptyFile));
    assert_eq!(
        bench.read(&a.build()).unwrap(),
        ("empty.bin".to_owned(), Vec::new())
    );
}

#[test]
fn refused_archives_say_why_and_leave_nothing() {
    use ArchiveError as E;
    let bench = Bench::new();
    let d = DATA;
    let refused = |bytes: &[u8]| bench.read(bytes).expect_err("refused");
    let raw = |a: RawArchive| refused(&a.build());

    assert!(matches!(
        raw(support::encrypted_data("a.bin", d)),
        E::Encrypted
    ));
    assert!(matches!(
        raw(support::encrypted_header("a.bin", d)),
        E::Encrypted
    ));
    for a in [
        support::zstd_method("a.bin", d),
        support::zstd_header("a.bin", d),
        support::chained_compressors("a.bin", d),
        support::many_coders("a.bin", d, 5),
        support::short_properties("a.bin", d, Method::Lzma),
    ] {
        let error = raw(a);
        assert!(matches!(error, E::UnsupportedMethod(_)), "{error:?}");
    }
    for a in [
        support::declared_dictionary("a.bin", d, support::LZMA2_384_MIB),
        support::dictionaries_over_the_sum("a.exe").0,
    ] {
        assert!(matches!(raw(a), E::TooMuchMemory));
    }
    assert!(matches!(raw(support::wrong_crc("a.bin", d)), E::Corrupt));
    assert!(matches!(
        raw(support::many_entries(crate::MAX_7Z_ENTRIES + 1, 12)),
        E::TooManyEntries
    ));
    assert!(matches!(
        raw(RawArchive::stored(&[("a.txt", d)])),
        E::NoContent
    ));
    assert!(matches!(refused(b"not an archive"), E::Corrupt));
    assert!(matches!(refused(b""), E::Corrupt));

    // Nothing is wrong with the neighbours of what is refused.
    assert!(
        bench
            .read(&support::missing_crc("a.bin", d).build())
            .is_ok()
    );
}

#[test]
fn declared_sizes_are_bounded_then_checked() {
    let bench = Bench::new();
    let refused = |a: &RawArchive| bench.read(&a.build()).expect_err("refused");
    let max = crate::MAX_CONTENT_SIZE;
    let over = support::lying_size("a.bin", DATA, max + 1);
    assert!(matches!(refused(&over), ArchiveError::ContentTooLarge));
    // Accepted, then the bytes are missing.
    let at = support::lying_size("a.bin", DATA, max);
    assert!(matches!(refused(&at), ArchiveError::Corrupt));
    for declared in [1, DATA.len() as u64 - 1, DATA.len() as u64 + 1] {
        let mut lie = support::lying_size("a.bin", DATA, declared);
        for crc in [lie.entries[0].crc, None] {
            lie.entries[0].crc = crc;
            assert!(
                matches!(refused(&lie), ArchiveError::Corrupt),
                "{declared} {crc:?}"
            );
        }
    }
    // What has to be walked through counts.
    let mut walk = RawArchive::stored(&[("before.txt", DATA), ("a.bin", DATA)]);
    walk.entries[0].size = crate::MAX_COPY_BYTES;
    walk.folders[0].sizes[0] = crate::MAX_COPY_BYTES + DATA.len() as u64;
    assert!(matches!(refused(&walk), ArchiveError::ContentTooLarge));
    // What comes after does not.
    let mut after = RawArchive::stored(&[("a.bin", DATA), ("z.txt", DATA)]);
    after.folders[0].sizes[0] = 3 * crate::MAX_COPY_BYTES;
    assert_eq!(bench.read(&after.build()).unwrap().1, DATA);
}

#[test]
fn an_archive_file_too_large_is_not_opened() {
    let bench = Bench::new();
    let path = bench.root.path().join("Huge.7z");
    let file = fs::File::create(&path).unwrap();
    // Sparse where the file system allows it.
    file.set_len(crate::MAX_ARCHIVE_FILE_BYTES + 1).unwrap();
    drop(file);
    let error = SevenZ::open(&path, &bench.cancel).err().expect("refused");
    assert!(matches!(error, ArchiveError::FileTooLarge));
}

#[test]
fn a_missing_archive_or_a_folder_is_an_io_error_without_a_path() {
    let bench = Bench::new();
    let folder = bench.root.path().join("Folder.7z");
    fs::create_dir(&folder).unwrap();
    for path in [folder, bench.root.path().join("Missing.7z")] {
        let error = SevenZ::open(&path, &bench.cancel).err().expect("refused");
        assert!(matches!(error, ArchiveError::Io(_)), "{error:?}");
        assert!(
            !format!("{error} {error:?}").contains("private"),
            "{error:?}"
        );
        assert!(!format!("{error:?}").contains("Folder.7z"), "{error:?}");
    }
    // `tempfile` quotes the path in its errors.
    let quoting = ContentDir::new_in(&bench.root.path().join("missing")).unwrap_err();
    assert!(quoting.to_string().contains("missing"));
    let error = write_error(quoting);
    assert!(
        !format!("{error} {error:?}").contains("missing"),
        "{error:?}"
    );
}

#[test]
fn a_list_too_long_to_read_is_refused_and_can_be_cancelled() {
    let bench = Bench::new();
    let slow = support::slow_header("a.bin", DATA).build();
    test_point::LIST_TIME.set(Duration::from_millis(10));
    let result = bench.read(&slow);
    test_point::LIST_TIME.set(Duration::from_secs(3600));
    assert!(
        matches!(result, Err(ArchiveError::ListTooLong)),
        "{result:?}"
    );
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            bench.cancel.store(true, Ordering::Relaxed);
        });
        // The time to list is that of this thread.
        let result = bench.read(&slow);
        assert!(matches!(result, Err(ArchiveError::Cancelled)), "{result:?}");
    });
    test_point::LIST_TIME.set(MAX_7Z_LIST_TIME);
}

#[test]
fn a_solid_block_is_read_once_up_to_the_wanted_entry_with_its_progress() {
    let bench = Bench::new();
    let (archive, wanted) = solid();
    let total = (1 << 19) + wanted.len() as u64;
    let mut seen = Vec::new();
    let extracted = bench.prepare_watched(&archive, &mut |p| {
        assert_eq!((p.total, p.entry), (total, "wanted.bin"));
        seen.push(p.done);
    });
    let extracted = extracted.unwrap();
    assert_eq!(
        fs::read(extracted.dir.path().join("wanted.bin")).unwrap(),
        wanted
    );
    assert!(seen.is_sorted());
    assert_eq!((seen.first(), seen.last()), (Some(&0), Some(&total)));
    assert!(seen.len() > 10, "{}", seen.len());
}

#[test]
fn a_cancellation_at_any_time_leaves_nothing() {
    let bench = Bench::new();
    let (archive, _) = solid();
    let (_, last) = with_points(0, 0, || bench.read(&archive).unwrap());
    // Listing, every chunk of the entry walked through, then of the wanted one.
    for at in 1..=last {
        bench.cancel.store(false, Ordering::Relaxed);
        let (result, points) = with_points(at, 0, || bench.read(&archive));
        assert!(
            matches!(result, Err(ArchiveError::Cancelled)),
            "{at}: {result:?}"
        );
        assert_eq!(points, at, "seen at once");
    }
    // Before anything, then while the interface shows the last progress.
    assert!(matches!(bench.read(&archive), Err(ArchiveError::Cancelled)));
    bench.cancel.store(false, Ordering::Relaxed);
    let result = bench.prepare_watched(&archive, &mut |p| {
        if p.done == p.total {
            bench.cancel.store(true, Ordering::Relaxed);
        }
    });
    assert!(matches!(result, Err(ArchiveError::Cancelled)));
    assert!(bench.gate.try_lock().is_ok());
}

#[test]
fn a_panic_of_the_decoder_condemns_the_archive_only() {
    let bench = Bench::new();
    let (archive, _) = solid();
    let (_, last) = with_points(0, 0, || bench.read(&archive).unwrap());
    for at in [1, 3, last] {
        let (result, _) = with_points(0, at, || bench.read(&archive));
        assert!(
            matches!(result, Err(ArchiveError::Corrupt)),
            "{at}: {result:?}"
        );
    }
    assert!(!bench.gate.is_poisoned());
    assert!(bench.read(&archive).is_ok());
}

#[test]
fn a_full_disk_is_said_and_leaves_nothing() {
    let bench = Bench::new();
    let (archive, _) = solid();
    let fail = |kind: io::ErrorKind| {
        test_point::WRITES.set(0);
        test_point::WRITE_ERROR.set(Some(kind));
        let result = bench.read(&archive);
        test_point::WRITE_ERROR.set(None);
        result.expect_err("the write failed")
    };
    for kind in [io::ErrorKind::StorageFull, io::ErrorKind::QuotaExceeded] {
        assert!(matches!(fail(kind), ArchiveError::DiskFull));
    }
    assert!(matches!(
        fail(io::ErrorKind::PermissionDenied),
        ArchiveError::Io(_)
    ));
    // The codes of the system: ENOSPC, EDQUOT; ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL, ERROR_DISK_QUOTA_EXCEEDED.
    #[cfg(unix)]
    let codes = [libc::ENOSPC, libc::EDQUOT];
    #[cfg(windows)]
    let codes = [112, 39, 1295];
    for code in codes {
        let error = write_error(io::Error::from_raw_os_error(code));
        assert!(matches!(error, ArchiveError::DiskFull), "{code}: {error:?}");
    }
}

#[test]
fn the_gate_is_waited_for_held_then_released() {
    let bench = Bench::new();
    let (archive, _) = solid();
    let held = bench.gate.lock().unwrap();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| bench.read(&archive).map(|_| ()));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!waiting.is_finished());
        drop(held);
        waiting.join().unwrap().unwrap();
    });

    // Held as soon as the archive is read, free as soon as the preparation returns.
    let mut looks = 0;
    let extracted = bench.prepare_watched(&archive, &mut |_| {
        looks += 1;
        assert!(bench.gate.try_lock().is_err());
    });
    assert!(looks > 0);
    drop(extracted.unwrap());
    assert!(bench.gate.try_lock().is_ok());

    // Poisoned by a scan that panicked: taken all the same.
    std::thread::scope(|scope| {
        let panicking = scope.spawn(|| {
            let _held = bench.gate.lock();
            panic!("test panic");
        });
        assert!(panicking.join().is_err());
    });
    assert!(bench.gate.is_poisoned());
    assert!(bench.read(&archive).is_ok());
}

#[test]
fn waiting_for_the_gate_can_be_cancelled() {
    let bench = Bench::new();
    let _held = bench.gate.lock().unwrap();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| bench.read(&solid().0).map(|_| ()));
        std::thread::sleep(Duration::from_millis(150));
        bench.cancel.store(true, Ordering::Relaxed);
        let result = waiting.join().unwrap();
        assert!(matches!(result, Err(ArchiveError::Cancelled)));
    });
}

/// A load without preparation cannot be cancelled: it gives up instead of freezing the window.
#[test]
fn a_bounded_wait_for_the_gate_ends_with_busy() {
    let mut bench = Bench::new();
    bench.gate_wait = Some(Duration::from_millis(150));
    let archive = solid().0;
    let held = bench.gate.lock().unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let bench = &bench;
        let archive = &archive;
        scope.spawn(move || sender.send(bench.read(archive).map(|_| ())));
        let result = receiver.recv_timeout(Duration::from_secs(5));
        // Lets a wait without end finish, so that the test fails instead of hanging.
        drop(held);
        assert!(matches!(result, Ok(Err(ArchiveError::Busy))), "{result:?}");
    });
    assert!(bench.read(&archive).is_ok());
}

/// `bench.prepare` checks after each one that a refusal leaves nothing, `bench.read` that a success is one file.
#[test]
fn damaged_archives_never_panic_nor_write_elsewhere() {
    let bench = Bench::new();
    let (mut read, mut refused) = (0, 0);
    let mut one = |bytes: &[u8]| match bench.read(bytes) {
        Ok(_) => read += 1,
        Err(_) => refused += 1,
    };
    for (_, archive) in support::corpus() {
        one(&archive);
        for eighth in 0..8 {
            one(&support::truncated(&archive, archive.len() * eighth / 8));
        }
        one(&support::truncated(&archive, archive.len() - 1));
        for seed in 0..12 {
            one(&support::mutated(&archive, seed));
            one(&support::mutated_data(&archive, seed));
        }
    }
    assert!(read > 50 && refused > 500, "{read} read, {refused} refused");
    assert_eq!(names(bench.root.path()), ["Game.7z", "private-tmp"]);
}

/// Whatever the extensions, an empty list included: the interface already decided to convert.
#[test]
fn a_zip_copy_is_always_prepared() {
    let spec = ContentSpec::ZipCopy {
        archive: PathBuf::from("Game.7z"),
    };
    for extensions in [&["zip", "exe", "bat"][..], &["7z"], &[]] {
        assert!(needs_preparation(&spec, &strings(extensions)));
    }
}
