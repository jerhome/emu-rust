//! `.7z` files for the unit tests. The hostile ones (`tests/support/sevenz.rs`) are for `tests/archives_7z.rs`.

use std::path::Path;

use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderMethod};

pub(crate) fn write_7z(path: &Path, files: &[(&str, &[u8])]) {
    let mut writer = ArchiveWriter::create(path).unwrap();
    writer.set_content_methods(vec![EncoderMethod::COPY.into()]);
    for (name, data) in files {
        writer
            .push_archive_entry(ArchiveEntry::new_file(name), Some(*data))
            .unwrap();
    }
    writer.finish().unwrap();
}
