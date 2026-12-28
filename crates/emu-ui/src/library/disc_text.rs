//! Texts of the machines with CDs added by the user (ADR 0025, design v8.4 section 8), and of the disks of an added
//! computer.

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

pub const WHICH_DISC: Tr = Tr::new("Quel disque lancer ?", "Which disc to start?");
pub const NO_DISC_CHANGE: Tr = Tr::new(
    "Ce core ne sait pas changer de disque pendant la partie.",
    "This core cannot change discs during the game.",
);

/// `cause`: one line, in English.
pub fn discs_refused(l: Lang, cause: &str) -> String {
    tr!(
        l,
        "Le core n'a pas accepté tous les disques du jeu. Cause : {cause}",
        "The core did not accept all the discs of the game. Cause: {cause}"
    )
}

/// `n` starts at 1. The name is that of a file of the user.
pub fn disc(l: Lang, n: usize, file: &str) -> String {
    let file = sanitize_core_text(file);
    tr!(l, "Disque {n} : {file}", "Disc {n}: {file}")
}

pub const NOT_STARTED_WITH_ALL_DISKS: Tr = Tr::new(
    "Le jeu n'a pas démarré avec toutes ses disquettes.",
    "The game did not start with all its disks.",
);
/// `cause`: one line, in English.
pub fn cause(l: Lang, cause: &str) -> String {
    tr!(l, "Cause : {cause}", "Cause: {cause}")
}

pub const DISKS_CHANGED: Tr = Tr::new(
    "Les disquettes du jeu ne sont pas celles qui étaient proposées.",
    "The disks of the game are not the ones that were offered.",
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
