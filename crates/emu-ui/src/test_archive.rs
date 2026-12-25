//! `.7z` files for the unit tests, made by the generator shared with the integration tests.

use std::path::Path;

use crate::sevenz::{Method, write};

pub(crate) fn write_7z(path: &Path, files: &[(&str, &[u8])]) {
    std::fs::write(path, write(Method::Copy, false, files, &[])).unwrap();
}
