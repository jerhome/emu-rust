//! Texts of the machines with CDs added by the user (ADR 0025, design v8.4 section 8).

use crate::lang::{Lang, Tr, tr};
use crate::ui::text::sanitize_core_text;

pub const NO_BIOS: Tr = Tr::new(
    "Aucun BIOS trouvé. Selon le core, le jeu peut ne pas démarrer ou marcher moins bien.",
    "No BIOS found. Depending on the core, the game may not start or may not run as well.",
);
pub const STOP_WARNING: Tr = Tr::new("Ne plus avertir", "Don't warn again");
pub const DEFINITION_GONE: Tr = Tr::new(
    "La définition de ce système n'a pas pu être écrite : elle a été supprimée entre-temps.",
    "The definition of this system could not be written: it was deleted in the meantime.",
);
pub const UNSUPPORTED_DISC: Tr = Tr::new(
    "Format de CD non pris en charge : convertissez le CD en .chd",
    "Unsupported CD format: convert the CD to .chd",
);

/// Goes on with the line of the end of a scan.
pub fn unsupported_discs(l: Lang, n: usize) -> String {
    tr!(
        l,
        ", {n} CD dans un format non pris en charge",
        ", CDs in an unsupported format: {n}"
    )
}

/// The names come from the `.info` of the core.
pub fn accepted_files(l: Lang, files: &[String]) -> String {
    let files: Vec<String> = files.iter().map(|f| sanitize_core_text(f)).collect();
    tr!(
        l,
        "Fichiers acceptés : {}.",
        "Accepted files: {}.",
        files.join(", ")
    )
}
