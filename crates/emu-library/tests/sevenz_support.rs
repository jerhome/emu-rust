//! What `sevenz-rust2` 0.29.0 does with each kind of archive of `tests/support/sevenz.rs`, with the limits of
//! ADR 0027. Two purposes: the generator really produces what it claims, and a version bump that changes an answer
//! shows here. Where the library READS an archive emu-rust must refuse, the test says so.

#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::io::Cursor;

use sevenz::{Entry, HeaderForm, Kind, Method, RawArchive};
use sevenz_rust2::{Archive, BlockDecoder, EncoderMethod, Error, Password};

/// Starting value of `MAX_7Z_HEADER_KIB` (design §2.1, still to be calibrated).
const HEADER_KIB: usize = 32_768;
/// `MAX_7Z_DECODER_KIB`: 256 MiB + 8 MiB.
const DECODER_KIB: usize = 270_336;
const MIB: u64 = 1 << 20;

const DATA: &[u8] = b"synthetic content, repeated a little: synthetic content, synthetic content";

type Files = Vec<(String, Vec<u8>)>;

fn list(bytes: &[u8]) -> Result<Archive, Error> {
    Archive::read_with_memory_limit(&mut Cursor::new(bytes), &Password::empty(), HEADER_KIB)
}

/// Decodes every entry with data, one thread; gives up after `max` bytes.
fn decode_up_to(bytes: &[u8], decoder_kib: usize, max: usize) -> Result<Files, Error> {
    let archive = list(bytes)?;
    let password = Password::empty();
    let mut source = Cursor::new(bytes);
    let (mut out, mut total) = (Vec::new(), 0);
    for block in 0..archive.blocks.len() {
        let decoder = BlockDecoder::new_with_memory_limit(
            1,
            decoder_kib,
            block,
            &archive,
            &password,
            &mut source,
        );
        decoder.for_each_entries(&mut |entry, reader| {
            let (mut data, mut buf) = (Vec::new(), [0u8; 4096]);
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                total += n;
                if total > max {
                    return Err(Error::Other("test cap reached".into()));
                }
                data.extend_from_slice(&buf[..n]);
            }
            if entry.has_stream {
                out.push((entry.name.clone(), data));
            }
            Ok(true)
        })?;
    }
    Ok(out)
}

fn decode(bytes: &[u8]) -> Result<Files, Error> {
    decode_up_to(bytes, DECODER_KIB, 16 << 20)
}

fn one(name: &str, data: &[u8]) -> Files {
    vec![(name.to_string(), data.to_vec())]
}

fn assert_unsupported(result: Result<impl std::fmt::Debug, Error>, method: &str) {
    assert!(
        matches!(&result, Err(Error::UnsupportedCompressionMethod(m)) if m == method),
        "{result:?}"
    );
}

/// Whether the error is a wrong CRC, which the library wraps in an `io::Error`.
fn is_crc_error(error: &Error) -> bool {
    match error {
        Error::ChecksumVerificationFailed => true,
        Error::Io(e, _) => e
            .get_ref()
            .and_then(|e| e.downcast_ref::<Error>())
            .is_some_and(is_crc_error),
        _ => false,
    }
}

// ------------------------------------------------------------------------------------------------ ordinary archives

#[test]
fn every_method_reads_back_solid_or_not() {
    let big: Vec<u8> = (0..60_000u32).flat_map(|i| (i / 7).to_le_bytes()).collect();
    let files = [("a/one.bin", &big[..]), ("a/two.bin", DATA), ("empty", b"")];
    for method in Method::ALL {
        for solid in [false, true] {
            let what = format!("{method:?} solid={solid}");
            let bytes = sevenz::write(method, solid, &files, &["a", "b"]);
            let archive = list(&bytes).unwrap();
            assert_eq!(archive.is_solid, solid, "{what}");
            assert_eq!(archive.blocks.len(), if solid { 1 } else { 3 }, "{what}");
            // Decoding order: the coder that reads the file first.
            let ids: Vec<&[u8]> = archive.blocks[0]
                .ordered_coder_iter()
                .map(|(_, c)| c.encoder_method_id())
                .collect();
            let expected: &[&[u8]] = match method {
                Method::Copy => &[EncoderMethod::ID_COPY],
                Method::Lzma => &[EncoderMethod::ID_LZMA],
                Method::Lzma2 => &[EncoderMethod::ID_LZMA2],
                Method::Ppmd => &[EncoderMethod::ID_PPMD],
                Method::Deflate => &[EncoderMethod::ID_DEFLATE],
                Method::Bzip2 => &[EncoderMethod::ID_BZIP2],
                Method::BcjLzma2 => &[EncoderMethod::ID_LZMA2, EncoderMethod::ID_BCJ_X86],
            };
            assert_eq!(ids, expected, "{what}");
            let dirs: Vec<&str> = archive
                .files
                .iter()
                .filter(|f| f.is_directory)
                .map(|f| f.name())
                .collect();
            assert_eq!(dirs, ["a", "b"], "{what}");
            for (name, data) in &files {
                let entry = archive.files.iter().find(|f| f.name() == *name).unwrap();
                assert_eq!(entry.size, data.len() as u64, "{what} {name}");
                assert!(entry.has_crc, "{what} {name}");
                assert_eq!(entry.crc, u64::from(crc32fast::hash(data)), "{what} {name}");
            }
            let read = decode(&bytes).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            let expected: Files = files
                .iter()
                .map(|(n, d)| (n.to_string(), d.to_vec()))
                .collect();
            assert!(read == expected, "{what}: contents differ");
        }
    }
}

#[test]
fn hand_built_entries_of_every_kind_in_every_header_form() {
    let mut archive = RawArchive::stored(&[("a.bin", DATA), ("b.bin", b"second")]);
    archive.entries[1].attributes = Some(0x20);
    archive
        .entries
        .insert(1, Entry::without_data("dir", Kind::Dir));
    archive
        .entries
        .push(Entry::without_data("empty.bin", Kind::EmptyFile));
    archive
        .entries
        .push(Entry::without_data("gone.bin", Kind::Anti));
    for header in [HeaderForm::Plain, HeaderForm::Lzma] {
        archive.header = header;
        let bytes = archive.build();
        let listed: Vec<_> = list(&bytes)
            .unwrap()
            .files
            .iter()
            .map(|f| {
                let attributes = f.has_windows_attributes.then_some(f.windows_attributes);
                let flags = (f.has_stream, f.is_directory, f.is_anti_item);
                (f.name.clone(), flags, f.size, attributes)
            })
            .collect();
        let name = str::to_string;
        assert_eq!(
            listed,
            [
                (name("a.bin"), (true, false, false), DATA.len() as u64, None),
                (name("dir"), (false, true, false), 0, None),
                (name("b.bin"), (true, false, false), 6, Some(0x20)),
                (name("empty.bin"), (false, false, false), 0, None),
                (name("gone.bin"), (false, false, true), 0, None),
            ]
        );
        assert_eq!(
            decode(&bytes).unwrap(),
            [
                (name("a.bin"), DATA.to_vec()),
                (name("b.bin"), b"second".to_vec())
            ]
        );
    }
}

// ------------------------------------------------------------------------------------------------ coders and memory

/// The library counts a dictionary at the size of the data when that is smaller: a small file declaring 384 MiB
/// is READ. Only emu-rust's own check of the properties refuses it.
#[test]
fn a_declared_dictionary_counts_only_if_the_data_is_as_large() {
    for (property, mib) in [
        (sevenz::LZMA2_192_MIB, 192),
        (sevenz::LZMA2_256_MIB, 256),
        (sevenz::LZMA2_384_MIB, 384),
    ] {
        let mut archive = sevenz::declared_dictionary("a.bin", DATA, property);
        let bytes = archive.build();
        let coder = list(&bytes).unwrap().blocks[0].coders[0].clone();
        assert_eq!(coder.properties(), [property]);
        assert_eq!(decode(&bytes).unwrap(), one("a.bin", DATA));

        archive.folders[0].sizes[0] = 400 * MIB;
        let result = decode(&archive.build());
        let refused = matches!(result, Err(Error::MaxMemLimited { .. }));
        assert_eq!(refused, mib > 256, "{mib} MiB: {result:?}");
        assert!(result.is_err(), "the data is shorter than declared");
    }
}

/// READ by the library (its bound for a folder is four times the limit): emu-rust must refuse it.
#[test]
fn dictionaries_over_the_sum_are_read() {
    let (archive, content) = sevenz::dictionaries_over_the_sum("a.exe");
    let bytes = archive.build();
    let coders = &list(&bytes).unwrap().blocks[0].coders;
    assert_eq!(coders[1].properties(), [sevenz::LZMA2_192_MIB]);
    for c in &coders[2..] {
        assert_eq!(c.properties()[1..5], (64u32 << 20).to_le_bytes());
    }
    assert_eq!(decode(&bytes).unwrap(), one("a.exe", &content));
}

#[test]
fn bcj2_reads_back_as_7zip_lays_it_out() {
    let (archive, content) = sevenz::bcj2("a.exe");
    let bytes = archive.build();
    let block = &list(&bytes).unwrap().blocks[0];
    assert_eq!(block.coders.len(), 4);
    assert_eq!(block.coders[0].num_in_streams(), 4);
    assert_eq!(block.packed_streams(), [4, 5, 6, 3]);
    assert_eq!(
        block.bind_pairs().collect::<Vec<_>>(),
        [(0, 1), (1, 2), (2, 3)]
    );
    assert_eq!(decode(&bytes).unwrap(), one("a.exe", &content));
}

/// READ by the library: emu-rust must refuse it.
#[test]
fn chained_compressors_are_read() {
    let bytes = sevenz::chained_compressors("a.bin", DATA).build();
    let block = &list(&bytes).unwrap().blocks[0];
    let ids: Vec<&[u8]> = block.coders.iter().map(|c| c.encoder_method_id()).collect();
    assert_eq!(ids, [EncoderMethod::ID_LZMA2, EncoderMethod::ID_DEFLATE]);
    assert_eq!(block.bind_pairs().collect::<Vec<_>>(), [(0, 1)]);
    assert_eq!(decode(&bytes).unwrap(), one("a.bin", DATA));
}

/// READ by the library: emu-rust must refuse it (`MAX_7Z_CODERS` is 4).
#[test]
fn more_than_four_coders_are_read() {
    let bytes = sevenz::many_coders("a.bin", DATA, 5).build();
    assert_eq!(list(&bytes).unwrap().blocks[0].coders.len(), 5);
    assert_eq!(decode(&bytes).unwrap(), one("a.bin", DATA));
}

#[test]
fn short_properties_are_listed_then_refused() {
    for (method, left) in [(Method::Lzma, 4), (Method::Lzma2, 0), (Method::Ppmd, 4)] {
        let bytes = sevenz::short_properties("a.bin", DATA, method).build();
        let archive = list(&bytes).unwrap();
        assert_eq!(archive.blocks[0].coders[0].properties().len(), left);
        let result = decode(&bytes);
        assert!(
            matches!(&result, Err(Error::Other(m)) if m.contains("properties too short")),
            "{method:?}: {result:?}"
        );
    }
}

#[test]
fn unknown_methods_are_listed_then_refused() {
    let bytes = sevenz::zstd_method("a.bin", DATA).build();
    assert_eq!(list(&bytes).unwrap().files[0].name(), "a.bin");
    assert_unsupported(decode(&bytes), "ZSTD");

    let bytes = sevenz::with_method_id("a.bin", DATA, &[0x7F, 0x01]).build();
    assert!(list(&bytes).is_ok());
    assert_unsupported(decode(&bytes), "[127, 1]");
}

#[test]
fn encryption_is_recognised_without_the_aes_feature() {
    let bytes = sevenz::encrypted_data("a.bin", DATA).build();
    let archive = list(&bytes).unwrap();
    assert!(archive.is_file_encrypted(0));
    assert_eq!(archive.files[0].crc, u64::from(crc32fast::hash(DATA)));
    assert_unsupported(decode(&bytes), "AES256_SHA256");

    let bytes = sevenz::encrypted_header("a.bin", DATA).build();
    assert_unsupported(list(&bytes), "AES256_SHA256");
}

// ------------------------------------------------------------------------------------------------- CRC, sizes, names

#[test]
fn a_missing_crc_is_read_and_a_wrong_one_is_an_error() {
    let bytes = sevenz::missing_crc("a.bin", DATA).build();
    assert!(!list(&bytes).unwrap().files[0].has_crc);
    assert_eq!(decode(&bytes).unwrap(), one("a.bin", DATA));

    let bytes = sevenz::wrong_crc("a.bin", DATA).build();
    assert_eq!(
        list(&bytes).unwrap().files[0].crc,
        u64::from(!crc32fast::hash(DATA))
    );
    let error = decode(&bytes).unwrap_err();
    assert!(is_crc_error(&error), "{error:?}");
}

#[test]
fn a_lying_size_is_listed_then_refused() {
    for declared in [1 << 40, DATA.len() as u64 + 1, DATA.len() as u64 - 1] {
        let bytes = sevenz::lying_size("a.bin", DATA, declared).build();
        assert_eq!(list(&bytes).unwrap().files[0].size, declared);
        let result = decode(&bytes);
        assert!(matches!(result, Err(Error::Io(..))), "{result:?}");
    }
}

/// The library cleans nothing: emu-rust must check every name.
#[test]
fn trapped_names_come_out_untouched() {
    for name in [
        "../evil.bin",
        "a/../../evil.bin",
        "/abs/evil.bin",
        "C:\\win\\evil.bin",
        "a/C:evil.bin",
        "a\\..\\evil.bin",
        "",
    ] {
        let bytes = RawArchive::stored(&[(name, DATA)]).build();
        assert_eq!(list(&bytes).unwrap().files[0].name(), name);
        assert_eq!(decode(&bytes).unwrap(), one(name, DATA));
    }
}

/// NUL ends a name in the format itself, so such an archive has one name too many.
#[test]
fn a_nul_or_invalid_utf16_in_a_name_makes_the_archive_unlistable() {
    let bytes = RawArchive::stored(&[("a\0b.bin", DATA)]).build();
    let result = list(&bytes);
    assert!(matches!(result, Err(Error::Other(_))), "{result:?}");

    let mut archive = RawArchive::stored(&[("a.bin", DATA)]);
    archive.entries[0].name = vec![0x61, 0xD800, 0x62];
    let result = list(&archive.build());
    assert!(matches!(result, Err(Error::Other(_))), "{result:?}");
}

/// Listed as ordinary files: only the attributes tell.
#[test]
fn links_show_in_the_attributes_only() {
    for attributes in [
        sevenz::ATTR_UNIX_SYMLINK,
        sevenz::ATTR_WINDOWS_REPARSE_POINT,
    ] {
        let bytes = sevenz::with_attributes("link", b"target", attributes).build();
        let entry = list(&bytes).unwrap().files[0].clone();
        assert!(entry.has_stream && !entry.is_directory && entry.has_windows_attributes);
        assert_eq!(entry.windows_attributes, attributes);
        assert_eq!(decode(&bytes).unwrap(), one("link", b"target"));
    }
    assert_eq!(
        (sevenz::ATTR_UNIX_SYMLINK >> 16) & 0o170_000,
        0o120_000,
        "S_IFLNK"
    );
}

#[test]
fn an_anti_item_is_flagged() {
    let bytes = sevenz::anti_item("a.bin", DATA, "gone.bin").build();
    let files = list(&bytes).unwrap().files;
    assert!(!files[0].is_anti_item);
    assert!(files[1].is_anti_item && !files[1].has_stream && !files[1].is_directory);
}

/// Both are READ: the limit of 4,096 entries is emu-rust's.
#[test]
fn thousands_of_long_names_fit_the_header_limit() {
    for count in [4096, 4097] {
        let bytes = sevenz::many_entries(count, 255).build();
        let files = list(&bytes).unwrap().files;
        assert_eq!(files.len(), count);
        assert!(files.iter().all(|f| f.name().chars().count() == 255));
        assert_eq!(decode(&bytes).unwrap().len(), count);
    }
}

// ------------------------------------------------------------------------------------------------- damaged archives

#[test]
fn truncation_at_any_length_is_refused() {
    let bytes = sevenz::write(
        Method::Lzma2,
        true,
        &[("a.bin", DATA), ("b.bin", DATA)],
        &[],
    );
    for len in 0..bytes.len() {
        let cut = sevenz::truncated(&bytes, len);
        assert_eq!(cut.len(), len);
        assert!(list(&cut).is_err(), "{len} bytes of {}", bytes.len());
    }
    assert_eq!(sevenz::truncated(&bytes, usize::MAX), bytes);
}

#[test]
fn a_patched_header_needs_its_crcs_repaired() {
    let bytes = RawArchive::stored(&[("a.bin", DATA)]).build();
    let header = sevenz::header_range(&bytes).unwrap();
    assert_eq!(header.end, bytes.len());
    let name = bytes.windows(3).rposition(|w| w == b"a\0.").unwrap();
    assert!(header.contains(&name));
    let mut patched = sevenz::patched(&bytes, name, b"z");
    assert!(matches!(list(&patched), Err(Error::NextHeaderCrcMismatch)));
    assert!(sevenz::repair_crcs(&mut patched));
    assert_eq!(list(&patched).unwrap().files[0].name(), "z.bin");

    let mut outside = sevenz::patched(&bytes, 12, &[0xFF; 8]);
    assert!(!sevenz::repair_crcs(&mut outside));
}

#[test]
fn mutations_are_reproducible_and_reach_the_parser() {
    let bytes = RawArchive::stored(&[("a.bin", DATA)]).build();
    let mut accepted_crcs = 0;
    for seed in 0..200 {
        let damaged = sevenz::mutated(&bytes, seed);
        assert_eq!(damaged, sevenz::mutated(&bytes, seed));
        accepted_crcs += u32::from(!matches!(
            list(&damaged),
            Err(Error::NextHeaderCrcMismatch | Error::ChecksumVerificationFailed)
        ));
    }
    assert!(accepted_crcs >= 160, "{accepted_crcs} of 200");
}

/// A panic of the library fails the test. Split in independent parts so that they run in parallel.
fn fuzz(part: usize) {
    const PARTS: usize = 4;
    const SEEDS: u64 = 150;
    let (mut listed, mut decoded) = (0, 0);
    for (i, (name, bytes)) in sevenz::corpus().iter().enumerate() {
        if i % PARTS != part {
            continue;
        }
        for seed in 0..SEEDS {
            let damaged = sevenz::mutated(bytes, seed);
            let result = std::panic::catch_unwind(|| {
                let listed = list(&damaged).is_ok();
                let decoded = listed && decode_up_to(&damaged, 65_536, 4 << 20).is_ok();
                (listed, decoded)
            });
            let Ok((l, d)) = result else {
                panic!("`{name}`, seed {seed}: the library panicked");
            };
            listed += u32::from(l);
            decoded += u32::from(d);
        }
    }
    println!("part {part}: {listed} listed, {decoded} decoded");
    assert!(listed > 0 && decoded > 0, "the corpus is refused at once");
}

#[test]
fn damaged_archives_never_panic_part_0() {
    fuzz(0);
}

#[test]
fn damaged_archives_never_panic_part_1() {
    fuzz(1);
}

#[test]
fn damaged_archives_never_panic_part_2() {
    fuzz(2);
}

#[test]
fn damaged_archives_never_panic_part_3() {
    fuzz(3);
}
