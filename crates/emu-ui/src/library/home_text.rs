//! Texts of the bottom pane of the library and of the « Infos » window (8.3).

use crate::lang::{Lang, Tr, tr};

pub const PANE_FOLD: Tr = Tr::new("Replier", "Collapse");
pub const PANE_UNFOLD: Tr = Tr::new("Déplier", "Expand");
/// Button of the pane, first entry of the menu of a card and title of the window.
pub const INFOS: Tr = Tr::new("Infos", "Info");

pub const SIGNAL_ERROR: Tr = Tr::new("⚠ Erreur", "⚠ Error");
pub const SIGNAL_BIOS: Tr = Tr::new("⚠ BIOS manquant", "⚠ Missing BIOS");
pub const SIGNAL_SWITCH: Tr = Tr::new("⚠ Bascule en attente", "⚠ Switch waiting");
pub const SIGNAL_SCAN: Tr = Tr::new("⚠ Fichiers non lus", "⚠ Skipped files");
pub const SIGNAL_PAD: Tr = Tr::new("⚠ Manette non reconnue", "⚠ Controller not recognized");

pub const INFOS_TITLE: Tr = Tr::new("Titre", "Title");
pub const INFOS_SYSTEM: Tr = Tr::new("Système", "System");
pub const INFOS_CORE: Tr = Tr::new("Core utilisé", "Core used");
pub const INFOS_NO_CORE: Tr = Tr::new("aucun core connu", "no known core");
pub const INFOS_RECOGNIZED: Tr = Tr::new("Reconnu", "Recognized");
pub const BY_CONTENT: Tr = Tr::new("par son contenu", "by its content");
pub const BY_SERIAL: Tr = Tr::new(
    "par le numéro de série du disque",
    "by the serial number of the disc",
);
pub const BY_NAME: Tr = Tr::new("par son nom de fichier", "by its file name");
pub const NOT_RECOGNIZED: Tr = Tr::new("non reconnu", "not recognized");
pub const INFOS_REGION: Tr = Tr::new("Région", "Region");
pub const REGION_UNKNOWN: Tr = Tr::new("inconnue", "unknown");
pub const INFOS_CD32X: Tr = Tr::new("CD 32X", "32X CD");
pub const CD32X_DETECTED: Tr = Tr::new("détecté", "detected");
pub const CD32X_MARKED: Tr = Tr::new("marqué par vous", "marked by you");
pub const INFOS_FILES: Tr = Tr::new("Fichiers", "Files");
pub const OPEN_GAME_FOLDER: Tr = Tr::new("Ouvrir le dossier", "Open the folder");

/// « Système : Super Nintendo ».
pub fn field(l: Lang, label: Tr, value: &str) -> String {
    let label = label.get(l);
    tr!(l, "{label} : {value}", "{label}: {value}")
}

pub fn core_not_installed(l: Lang, core: &str) -> String {
    tr!(l, "{core} — non installé", "{core} — not installed")
}

/// `entry`: the file of the archive that is launched.
pub fn file_read(l: Lang, path: &str, entry: &str) -> String {
    tr!(
        l,
        "{path} — fichier lu : {entry}",
        "{path} — file read: {entry}"
    )
}
