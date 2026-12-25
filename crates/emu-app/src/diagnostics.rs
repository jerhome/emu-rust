//! Checks of the core before it is loaded.

use std::path::Path;

use emu_ui::lang::Message;
use emu_ui::native_text;

/// Shared-library extension expected by libretro cores on this OS.
pub const CORE_EXTENSION: &str = if cfg!(windows) {
    "dll"
} else if cfg!(target_os = "macos") {
    "dylib"
} else {
    "so"
};

/// Checks the core path before loading; the returned message replaces a cryptic loader error.
pub fn check_core(core: &Path) -> Result<(), Message> {
    if !core.is_file() {
        return Err(native_text::core_not_found(core, CORE_EXTENSION));
    }
    let ext = core.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !ext.eq_ignore_ascii_case(CORE_EXTENSION) {
        return Err(native_text::core_of_another_system(core, CORE_EXTENSION));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_core_names_the_extension() {
        let e = check_core(Path::new("/nonexistent/core")).unwrap_err();
        assert!(e.log().starts_with("core not found: core\n"), "{}", e.log());
        assert!(e.log().contains(CORE_EXTENSION));
    }

    #[test]
    fn wrong_extension_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("diag.txt");
        std::fs::write(&f, b"x").unwrap();
        let e = check_core(&f).unwrap_err();
        assert!(e.log().starts_with("diag.txt does not have"), "{}", e.log());
    }
}
