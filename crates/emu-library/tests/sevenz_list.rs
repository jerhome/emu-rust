//! `emu_library::archive`: listing of `.zip` and `.7z` from their header (ADR 0027).

#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use emu_library::archive::{
    ArchiveEntryInfo, EntryAccess, ListError, MAX_7Z_ENTRIES, MAX_ARCHIVE_FILE_BYTES, list_entries,
    list_extensions,
};
use sevenz::{Entry, Folder, Kind, Method, RawArchive};
use test_dir::TestDir;

const DATA: &[u8] = b"synthetic content, no game here";

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        w.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

struct Dir(TestDir);

impl Dir {
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn list(&self, archive: &RawArchive) -> Result<Vec<ArchiveEntryInfo>, ListError> {
        list_entries(&self.file("a.7z", &archive.build()))
    }

    fn access(&self, archive: &RawArchive) -> EntryAccess {
        self.list(archive).unwrap()[0].access.clone()
    }
}

fn dir() -> Dir {
    Dir(TestDir::new())
}

#[test]
fn both_formats_list_the_same_entries() {
    let d = dir();
    let files = [("dir/Game.GB", DATA), ("b.txt", b"x"), ("c.gb", b"")];
    let zip = d.file("a.ZIP", &zip_of(&files));
    let expected = list_entries(&zip).unwrap();
    assert_eq!(expected.len(), 3);
    assert_eq!(expected[0].crc32, Some(crc32fast::hash(DATA)));
    for solid in [false, true] {
        let path = d.file("a.7Z", &sevenz::write(Method::Lzma2, solid, &files, &[]));
        assert_eq!(list_entries(&path).unwrap(), expected, "solid={solid}");
        assert_eq!(list_extensions(&path).unwrap(), ["gb", "txt"]);
    }
    assert_eq!(list_extensions(&zip).unwrap(), ["gb", "txt"]);
}

#[test]
fn folders_links_and_deletion_marks_are_not_files() {
    let d = dir();
    let mut a = RawArchive::stored(&[("a.gb", DATA), ("link.nes", b"a.gb"), ("junction.md", b"x")]);
    a.entries[1].attributes = Some(sevenz::ATTR_UNIX_SYMLINK);
    a.entries[2].attributes = Some(sevenz::ATTR_WINDOWS_REPARSE_POINT);
    a.entries.push(Entry::without_data("dir.sfc", Kind::Dir));
    a.entries.push(Entry::without_data("gone.gg", Kind::Anti));
    a.entries
        .push(Entry::without_data("empty.sms", Kind::EmptyFile));
    let is_file: Vec<bool> = d.list(&a).unwrap().iter().map(|e| e.is_file).collect();
    assert_eq!(is_file, [true, false, false, false, false, true]);
    assert_eq!(
        list_extensions(&d.0.path().join("a.7z")).unwrap(),
        ["gb", "sms"]
    );
}

/// Names come out as stored, but only the last component gives an extension.
#[test]
fn trapped_names_never_leave_their_last_component() {
    let d = dir();
    let names = ["../up.gb", "/abs/x.nes", "C:\\win\\y.md", "", "z.sfc/.."];
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, DATA)).collect();
    let listed = d.list(&RawArchive::stored(&files)).unwrap();
    let out: Vec<&str> = listed.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(out, names);
    assert_eq!(
        list_extensions(&d.0.path().join("a.7z")).unwrap(),
        ["gb", "nes", "md"]
    );
}

#[test]
fn access_is_told_from_the_declared_coders() {
    use EntryAccess::{Encrypted, Readable, TooMuchMemory};
    let d = dir();
    let unsupported = |m: &str| EntryAccess::Unsupported(m.to_owned());
    let declared = |property| d.access(&sevenz::declared_dictionary("a.md", DATA, property));
    assert_eq!(declared(sevenz::LZMA2_256_MIB), Readable);
    assert_eq!(declared(sevenz::LZMA2_384_MIB), TooMuchMemory);
    assert_eq!(declared(40), TooMuchMemory);
    assert_eq!(declared(41), unsupported("LZMA2 mal déclarée"));
    assert_eq!(
        d.access(&sevenz::dictionaries_over_the_sum("a.md").0),
        TooMuchMemory
    );
    assert_eq!(
        d.access(&sevenz::chained_compressors("a.md", DATA)),
        unsupported("DEFLATE puis LZMA2")
    );
    assert_eq!(d.access(&sevenz::many_coders("a.md", DATA, 4)), Readable);
    assert_eq!(
        d.access(&sevenz::many_coders("a.md", DATA, 5)),
        unsupported("5 méthodes enchaînées")
    );
    for (method, name) in [
        (Method::Lzma, "LZMA"),
        (Method::Lzma2, "LZMA2"),
        (Method::Ppmd, "PPMD"),
    ] {
        assert_eq!(
            d.access(&sevenz::short_properties("a.md", DATA, method)),
            unsupported(&format!("{name} mal déclarée"))
        );
    }
    assert_eq!(
        d.access(&sevenz::zstd_method("a.md", DATA)),
        unsupported("ZSTD")
    );
    assert_eq!(
        d.access(&sevenz::with_method_id("a.md", DATA, &[0x7F, 0x01])),
        unsupported("méthode inconnue 7F01")
    );
    assert_eq!(d.access(&sevenz::encrypted_data("a.md", DATA)), Encrypted);
}

/// BCJ2 with LZMA2 256 MiB and two LZMA of 1 MiB, what 7-Zip writes in "ultra" for a program.
#[test]
fn an_ultra_archive_fits_the_memory_bound_and_literal_tables_count() {
    let d = dir();
    let (mut a, _) = sevenz::bcj2("a.md");
    let coders = &mut a.folders[0].coders;
    coders[1].props = vec![sevenz::LZMA2_256_MIB];
    for c in &mut coders[2..] {
        c.props = vec![3 + 9 * 5 * 2]; // lc=3 lp=0 pb=2
        c.props.extend_from_slice(&(1u32 << 20).to_le_bytes());
    }
    assert_eq!(d.access(&a), EntryAccess::Readable);
    // The same dictionaries, with literal tables of 6 MiB each (lc=8 lp=4).
    for c in &mut a.folders[0].coders[2..] {
        c.props[0] = 8 + 9 * 4;
    }
    assert_eq!(d.access(&a), EntryAccess::TooMuchMemory);
    a.folders[0].coders[2].props[0] = 225;
    let access = d.access(&a);
    assert_eq!(
        access,
        EntryAccess::Unsupported("LZMA mal déclarée".to_owned())
    );
}

/// The intermediate stream escapes every declared size, filter in between or not.
#[test]
fn a_filter_does_not_hide_a_compressor_behind_another() {
    let d = dir();
    let mut a = sevenz::chained_compressors("a.md", DATA);
    let old = a.folders.remove(0);
    let [outer, inner]: [_; 2] = old.coders.try_into().unwrap();
    let coders = vec![outer, sevenz::Coder::copy(), inner];
    let mut folder = Folder::chain(coders, old.packed[0].clone(), old.sizes[0], 1);
    folder.sizes[1] = old.sizes[1];
    folder.sizes[2] = old.sizes[1];
    a.folders.push(folder);
    assert_eq!(
        d.access(&a),
        EntryAccess::Unsupported("DEFLATE puis LZMA2".to_owned())
    );
}

/// Two folders: only the entries of the unreadable one are marked.
#[test]
fn access_is_per_entry() {
    let d = dir();
    let mut a = RawArchive::stored(&[("a.md", DATA), ("b.md", DATA)]);
    a.entries
        .insert(1, Entry::without_data("empty.md", Kind::EmptyFile));
    let zstd = sevenz::zstd_method("c.txt", DATA);
    a.folders.extend(zstd.folders);
    a.entries.extend(zstd.entries);
    let listed = d.list(&a).unwrap();
    let readable: Vec<bool> = listed
        .iter()
        .map(|e| e.access == EntryAccess::Readable)
        .collect();
    assert_eq!(readable, [true, true, true, false]);
}

#[test]
fn the_entry_bound_accepts_4096_long_names() {
    let d = dir();
    let listed = d.list(&sevenz::many_entries(MAX_7Z_ENTRIES, 255)).unwrap();
    assert_eq!(listed.len(), MAX_7Z_ENTRIES);
    let one_more = d.list(&sevenz::many_entries(MAX_7Z_ENTRIES + 1, 255));
    assert!(matches!(one_more, Err(ListError::TooLarge)), "{one_more:?}");
}

#[test]
fn unreadable_archives_say_why() {
    let d = dir();
    let hidden = d.list(&sevenz::encrypted_header("a.md", DATA));
    assert!(matches!(hidden, Err(ListError::Encrypted)), "{hidden:?}");
    let zstd = d.file("zstd.7z", &sevenz::zstd_header("a.md", DATA).build());
    for r in [
        list_entries(&zstd).map(|_| ()),
        list_extensions(&zstd).map(|_| ()),
    ] {
        let e = r.unwrap_err();
        assert!(
            matches!(&e, ListError::Unsupported(m) if m == "ZSTD"),
            "{e:?}"
        );
        assert_eq!(e.to_string(), "compression non prise en charge : ZSTD");
    }
    let good = RawArchive::stored(&[("a.md", DATA)]).build();
    for bytes in [&good[..good.len() - 1], &good[..20], b"", b"7z not at all"] {
        let r = list_entries(&d.file("cut.7z", bytes));
        assert!(matches!(r, Err(ListError::Corrupt)), "{r:?}");
    }
    let r = list_entries(&d.0.path().join("absent.7z"));
    assert!(matches!(r, Err(ListError::Io(_))), "{r:?}");
    let r = list_entries(d.0.path());
    assert!(r.is_err(), "{r:?}");

    // Sparse where the file system can.
    let path = d.file("big.7z", &good);
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(MAX_ARCHIVE_FILE_BYTES + 1).unwrap();
    let r = list_entries(&path);
    assert!(matches!(r, Err(ListError::TooLarge)), "{r:?}");
    file.set_len(MAX_ARCHIVE_FILE_BYTES).unwrap();
    assert!(list_entries(&path).is_ok(), "trailing bytes are harmless");
}

#[cfg(unix)]
#[test]
fn a_fifo_is_refused_without_waiting() {
    let d = dir();
    for name in ["a.7z", "a.zip"] {
        let fifo = d.0.path().join(name);
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("mkfifo unavailable: skipped");
            return;
        }
        let r = list_entries(&fifo);
        assert!(matches!(r, Err(ListError::Io(_))), "{r:?}");
    }
}
