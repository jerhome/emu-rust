//! Texts of the export and import of an added machine (design v8.4 section 7).

use crate::custom::transfer::TransferError;
use crate::lang::{Lang, Message, Tr, tr};
use crate::ui::text::sanitize_core_line;

pub const EXPORT: Tr = Tr::new("Exporter…", "Export…");
pub const EXPORT_TITLE: Tr = Tr::new("Exporter une machine", "Export a machine");
pub const EXPORT_HERE: Tr = Tr::new("Exporter dans ce dossier", "Export to this folder");
pub const EXPORT_DONE: Tr = Tr::new("Machine exportée", "Machine exported");
pub const EXPORT_FAILED: Tr = Tr::new("Export impossible", "Cannot export");
pub const CONFIG_LOCKED: Tr = Tr::new(
    "config.toml est invalide : les touches et les options de la machine ne peuvent pas être lues. \
     Corrigez ce fichier, puis réessayez.",
    "config.toml is invalid: the keys and the options of the machine cannot be read. Fix this file, then try again.",
);
pub const CHOOSING: Tr = Tr::new(
    "Choisissez dans la fenêtre du système.",
    "Choose in the system window.",
);
pub const WORKING: Tr = Tr::new("Un instant…", "One moment…");
pub const CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const INTERRUPTED: Tr = Tr::new("La tâche s'est interrompue.", "The task was interrupted.");

pub fn exported(l: Lang, file: &str) -> String {
    tr!(
        l,
        "Fichier écrit : {}",
        "File written: {}",
        sanitize_core_line(file)
    )
}

/// Names of options, keys and buttons: never what they hold.
pub fn left_out(l: Lang, names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|n| sanitize_core_line(n)).collect();
    tr!(
        l,
        "Laissé de côté (propre à cet ordinateur, ou refusé dans un fichier) : {}",
        "Left out (specific to this computer, or not allowed in a file): {}",
        names.join(", ")
    )
}

pub fn folder_refused(l: Lang, cause: &str) -> String {
    tr!(
        l,
        "Le fichier n'a pas pu être écrit dans ce dossier : {cause}. Choisissez-en un autre.",
        "The file could not be written in this folder: {cause}. Choose another one."
    )
}

pub fn cannot_export(l: Lang, cause: &str) -> String {
    tr!(
        l,
        "Cette machine ne peut pas être exportée : {cause}.",
        "This machine cannot be exported: {cause}."
    )
}

pub const IMPORT: Tr = Tr::new("Importer…", "Import…");
pub const IMPORT_TITLE: Tr = Tr::new("Importer une machine", "Import a machine");
pub const IMPORT_FAILED: Tr = Tr::new("Import impossible", "Cannot import");
pub const NOT_A_FILE: Tr = Tr::new(
    "Ce n'est pas un fichier ordinaire.",
    "This is not a regular file.",
);
pub const IMPORT_BUSY: Tr = Tr::new(
    "Un rangement, une recherche de base d'identification ou la mise à jour de la liste des machines est en cours : \
     réessayez à la fin.",
    "ROMs are being organized, an identification database is being searched, or the list of machines is being \
     updated: try again when it is over.",
);
pub const MACHINE_CHANGED: Tr = Tr::new(
    "Cette machine a été ajoutée ou supprimée entre-temps. Recommencez l'import.",
    "This machine was added or deleted in the meantime. Start the import again.",
);

pub fn unreadable(l: Lang, cause: &str) -> String {
    tr!(
        l,
        "Le fichier n'a pas pu être lu : {cause}.",
        "The file could not be read: {cause}."
    )
}

/// Why a file is refused; the cause itself stays in English.
pub fn refused_file(error: &TransferError) -> Message {
    match error {
        TransferError::TooLarge => Tr::new(
            "Le fichier est trop gros pour une machine exportée.",
            "The file is too large for an exported machine.",
        )
        .into(),
        TransferError::NotMachineFile => Tr::new(
            "Ce fichier n'est pas une machine exportée par emu-rust.",
            "This file is not a machine exported by emu-rust.",
        )
        .into(),
        TransferError::NewerFormat(_) => Tr::new(
            "Ce fichier vient d'une version plus récente d'emu-rust. Mettez emu-rust à jour, puis réessayez.",
            "This file comes from a newer version of emu-rust. Update emu-rust, then try again.",
        )
        .into(),
        other => {
            let cause = other.to_string();
            Message::new(|l| damaged(l, &cause))
        }
    }
}

fn damaged(l: Lang, cause: &str) -> String {
    tr!(
        l,
        "Le fichier est abîmé ou contient une valeur refusée ({cause}). Rien n'a été importé.",
        "The file is damaged or has a value that is not allowed ({cause}). Nothing was imported."
    )
}

pub fn official(l: Lang, name: &str) -> String {
    tr!(
        l,
        "emu-rust prend déjà en charge cette machine : {name}.",
        "emu-rust already supports this machine: {name}."
    )
}

pub fn same_database(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Cette machine fait double emploi avec une machine déjà ajoutée : {}.",
        "This machine duplicates one that is already added: {}.",
        sanitize_core_line(name)
    )
}

pub fn broken_definition(l: Lang, file: &str, cause: &str) -> String {
    tr!(
        l,
        "Le dossier des définitions contient déjà {}, qui a une erreur ({}). Corrigez ou retirez ce fichier.",
        "The definitions folder already holds {}, which has an error ({}). Fix or remove this file.",
        sanitize_core_line(file),
        sanitize_core_line(cause)
    )
}

pub fn definition_refused(l: Lang, cause: &str) -> String {
    tr!(
        l,
        "La définition de la machine est refusée : {cause}.",
        "The definition of the machine is refused: {cause}."
    )
}

pub const REPLACE_TITLE: Tr = Tr::new("Machine déjà là", "Machine already there");
pub const REPLACE: Tr = Tr::new("Remplacer", "Replace");
pub const SETTINGS_TITLE: Tr = Tr::new(
    "Touches et options différentes",
    "Different keys and options",
);
pub const SETTINGS_BODY: Tr = Tr::new(
    "Le fichier contient d'autres touches ou d'autres options que les vôtres.",
    "The file has keys or options that differ from yours.",
);
pub const KEEP_MINE: Tr = Tr::new("Garder les miens", "Keep mine");
pub const USE_FILE: Tr = Tr::new("Prendre ceux du fichier", "Use those of the file");

pub fn replace_body(l: Lang, name: &str) -> String {
    tr!(
        l,
        "La machine « {} » est déjà là. La remplacer par celle du fichier ? Ses jeux et leurs sauvegardes ne sont pas \
         touchés.",
        "The machine \"{}\" is already there. Replace it with the one from the file? Its games and their saves are not \
         affected.",
        sanitize_core_line(name)
    )
}

/// The other machines whose options would change with those of the core.
pub fn shared_core(l: Lang, core: &str, machines: &str) -> String {
    tr!(
        l,
        "Les options du core {} valent aussi pour : {}.",
        "The options of the core {} also apply to: {}.",
        sanitize_core_line(core),
        sanitize_core_line(machines)
    )
}

pub fn not_imported(l: Lang, cause: &str) -> String {
    tr!(
        l,
        "Réglages non enregistrés : {cause}. Rien n'a été importé.",
        "Settings not saved: {cause}. Nothing was imported."
    )
}

/// The settings were not saved, and the definition could not be put back.
pub fn half_imported(l: Lang, cause: &str, undo: &str) -> String {
    tr!(
        l,
        "Réglages non enregistrés : {cause}. La définition du fichier est restée en place : {undo}.",
        "Settings not saved: {cause}. The definition from the file is still there: {undo}."
    )
}

pub const CORE_TITLE: Tr = Tr::new("Core absent", "Missing core");
pub const INSTALL: Tr = Tr::new("Installer et importer", "Install and import");
pub const WITHOUT_CORE: Tr = Tr::new("Importer sans installer", "Import without installing");
pub const NO_CORE_HERE: Tr = Tr::new(
    "Aucun core de cette machine n'existe pour ce système. Vous pouvez l'importer sans installer de core.",
    "No core of this machine exists for this system. You can import it without installing a core.",
);

pub fn core_body(l: Lang, cores: &[String]) -> String {
    let cores = sanitize_core_line(&cores.join(", "));
    tr!(
        l,
        "Aucun core de cette machine n'est installé. Le premier qui existe pour ce système sera téléchargé : {cores}. \
         Sans core, la machine est importée mais ses jeux ne peuvent pas être lancés.",
        "No core of this machine is installed. The first one that exists for this system will be downloaded: {cores}. \
         Without a core, the machine is imported but its games cannot be started."
    )
}

/// The agreement of « Contenu non vérifié », for every core that may be installed.
pub fn unverified(l: Lang, cores: &[String]) -> String {
    let cores = sanitize_core_line(&cores.join(", "));
    tr!(
        l,
        "Contenu non vérifié : emu-rust n'a pas examiné {cores}. Un tel core peut contenir des fichiers système \
         d'origine dont le statut n'est pas vérifié. Usage personnel uniquement. L'installer vaut accord.",
        "Unverified content: emu-rust has not examined {cores}. Such a core may contain original system files whose \
         status is not verified. Personal use only. Installing it means you agree."
    )
}

/// `why` is a whole sentence.
pub fn install_failed(l: Lang, why: &str) -> String {
    tr!(
        l,
        "Le core n'a pas été installé, et rien n'a été importé. {why}",
        "The core was not installed, and nothing was imported. {why}"
    )
}
