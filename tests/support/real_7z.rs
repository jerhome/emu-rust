//! What the folder of real archives (`EMU_7Z_DIR`) must hold for the two `real_7z` tests to mean something (ticket
//! #19). Include with `#[path = "../../../tests/support/real_7z.rs"] mod real_7z;`; the crate needs `sevenz-rust2`.

use std::path::{Path, PathBuf};

use sevenz_rust2::{Archive, Coder, EncoderMethod, Password};

/// A 7z archive does not say which 7-Zip made it: the name does.
const VERSIONS: [(&str, &str); 2] = [("old-", "7-Zip 24.08"), ("new-", "7-Zip 26.06")];
const BIG_DICTIONARY: u64 = 256 << 20;

/// The `.7z` of `dir`, sorted. Panics, naming all that is missing, unless there is at least one of each version, one
/// with a 256 MiB dictionary and one with BCJ2.
pub fn archives(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("EMU_7Z_DIR {}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "7z"))
        .collect();
    paths.sort();
    let mut missing = Vec::new();
    for (prefix, version) in VERSIONS {
        let made_by = |p: &PathBuf| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(prefix))
        };
        if !paths.iter().any(made_by) {
            missing.push(format!("an archive of {version} (`{prefix}*.7z`)"));
        }
    }
    let coders: Vec<Coder> = paths
        .iter()
        .flat_map(|path| {
            let archive = Archive::open_with_password(path, &Password::empty())
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            archive.blocks.into_iter().flat_map(|b| b.coders)
        })
        .collect();
    if !coders.iter().any(|c| dictionary(c) >= BIG_DICTIONARY) {
        missing.push("an archive with a 256 MiB dictionary".to_owned());
    }
    let bcj2 = |c: &Coder| c.encoder_method_id() == EncoderMethod::ID_BCJ2;
    if !coders.iter().any(bcj2) {
        missing.push("an archive with BCJ2".to_owned());
    }
    assert!(
        missing.is_empty(),
        "EMU_7Z_DIR {} lacks: {}",
        dir.display(),
        missing.join(", ")
    );
    paths
}

/// Dictionary declared by a LZMA or LZMA2 coder, 0 for another.
fn dictionary(coder: &Coder) -> u64 {
    let id = coder.encoder_method_id();
    match *coder.properties() {
        [p, ..] if id == EncoderMethod::ID_LZMA2 && p < 40 => {
            u64::from(2 | (p & 1)) << (p / 2 + 11)
        }
        [_, a, b, c, d, ..] if id == EncoderMethod::ID_LZMA => {
            u64::from(u32::from_le_bytes([a, b, c, d]))
        }
        _ => 0,
    }
}
