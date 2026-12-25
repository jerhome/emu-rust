//! emu-library (scan) and emu-runtime (launch) cannot share constants (graph of the crates): what the scan accepts must
//! be what the launch extracts (design v8.1 §2.1).

use emu_library::archive as scan;

#[test]
fn the_scan_and_the_launch_have_the_same_bounds() {
    assert_eq!(
        scan::MAX_ARCHIVE_FILE_BYTES,
        emu_runtime::MAX_ARCHIVE_FILE_BYTES
    );
    assert_eq!(scan::MAX_7Z_ENTRIES, emu_runtime::MAX_7Z_ENTRIES);
    assert_eq!(scan::MAX_7Z_HEADER_KIB, emu_runtime::MAX_7Z_HEADER_KIB);
    assert_eq!(scan::MAX_7Z_LIST_TIME, emu_runtime::MAX_7Z_LIST_TIME);
    assert_eq!(scan::MAX_7Z_DECODER_KIB, emu_runtime::MAX_7Z_DECODER_KIB);
    assert_eq!(scan::MAX_7Z_CODERS, emu_runtime::MAX_7Z_CODERS);
    // Those of a CD.
    assert_eq!(
        scan::MAX_DISC_ARCHIVE_BYTES,
        emu_runtime::MAX_DISC_ARCHIVE_BYTES
    );
    assert_eq!(scan::MAX_DISC_BYTES, emu_runtime::MAX_DISC_BYTES);
}
