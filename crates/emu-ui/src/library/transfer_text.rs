//! Texts of the export and import of an added machine (design v8.4 section 7).

use crate::custom::transfer::{LeftOut, LeftOutKind, TransferError, shown_cause};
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

const KEY: Tr = Tr::new("touche", "key");
const BUTTON: Tr = Tr::new("bouton", "button");
const OPTION: Tr = Tr::new("option", "option");

/// What each entry is, its name and its core: never what it holds.
pub fn left_out(l: Lang, entries: &[LeftOut]) -> String {
    let names: Vec<String> = entries
        .iter()
        .map(|entry| {
            let kind = match entry.kind {
                LeftOutKind::Key => KEY,
                LeftOutKind::Button => BUTTON,
                LeftOutKind::Option => OPTION,
            };
            let line = format!("{} {} ({})", kind.get(l), entry.name, entry.core);
            sanitize_core_line(&line)
        })
        .collect();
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

pub fn cannot_export(l: Lang, error: &TransferError) -> String {
    let cause = refused_value(l, error);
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

/// What is wrong in a machine or in its file; what `toml` and emu-library say stays in English.
fn refused_value(l: Lang, error: &TransferError) -> String {
    match error {
        TransferError::UnknownMachine => tr!(
            l,
            "ce n'est pas une machine ajoutée",
            "it is not an added machine"
        ),
        TransferError::TooLarge => tr!(l, "fichier trop gros", "file too large"),
        TransferError::NotMachineFile => tr!(
            l,
            "ce n'est pas une machine exportée",
            "it is not an exported machine"
        ),
        TransferError::NewerFormat(n) => tr!(l, "format {n} trop récent", "format {n} too new"),
        TransferError::NotUtf8 => tr!(l, "le texte n'est pas en UTF-8", "the text is not UTF-8"),
        TransferError::NoFormat => tr!(
            l,
            "numéro de format absent ou refusé",
            "format number missing or not allowed"
        ),
        TransferError::Syntax(why) => tr!(l, "syntaxe refusée : {why}", "invalid syntax: {why}"),
        TransferError::Definition(why) => {
            let why = shown_cause(l, why);
            tr!(l, "définition refusée : {why}", "invalid definition: {why}")
        }
        TransferError::UnknownCore(core) => tr!(
            l,
            "core absent de cette machine : {core}",
            "not a core of this machine: {core}"
        ),
        TransferError::TooManyEntries(table) => tr!(
            l,
            "trop d'entrées dans {table}",
            "too many entries in {table}"
        ),
        TransferError::UnknownKey(key) => tr!(l, "touche inconnue : {key}", "unknown key: {key}"),
        TransferError::ModifierKey(key) => tr!(
            l,
            "touche réservée aux raccourcis : {key}",
            "key reserved for shortcuts: {key}"
        ),
        TransferError::DuplicateKey(key) => tr!(
            l,
            "touche utilisée deux fois : {key}",
            "key bound twice: {key}"
        ),
        TransferError::UnknownPort(port) => tr!(l, "port inconnu : {port}", "unknown port: {port}"),
        TransferError::UnknownButton(button) => {
            tr!(l, "bouton inconnu : {button}", "unknown button: {button}")
        }
        TransferError::InvalidOption(option) => tr!(
            l,
            "option refusée : {option}",
            "option not allowed: {option}"
        ),
    }
}

/// Why a file is refused.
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
        other => Message::new(|l| damaged(l, &refused_value(l, other))),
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

pub const OTHER_KIND: Tr = Tr::new(
    "La machine en place et celle du fichier sont de nature différente : l'une a des CD, l'autre des cartouches. Les \
     jeux en place seraient perdus. Rien n'a été importé.",
    "The machine already there and the one in the file are of different kinds: one has CDs, the other has cartridges. \
     The games already there would be lost. Nothing was imported.",
);

/// The formats or the cores of both machines do not fit in one definition.
pub fn not_all_kept(l: Lang, cause: &str) -> String {
    tr!(
        l,
        "La machine aurait trop de formats de fichiers ou de cores, les siens et ceux du fichier ({cause}). Rien n'a été importé, \
         pour ne perdre aucun jeu ni aucune sauvegarde.",
        "The machine would have too many file formats or cores, its own and those of the file ({cause}). Nothing was imported, \
         so that no game and no save is lost."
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
         touchés. Les formats de fichiers qu'elle accepte déjà sont gardés, en plus de ceux du fichier. Ses cores restent les \
         premiers, dans leur ordre ; ceux du fichier viennent à la suite.",
        "The machine \"{}\" is already there. Replace it with the one from the file? Its games and their saves are not \
         affected. The file formats it already accepts are kept, in addition to those of the file. Its cores stay \
         first, in their order; those of the file come after them.",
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
pub const NO_CORE_IN_PLACE: Tr = Tr::new(
    "Aucun core en place n'existe pour ce système.",
    "No core already there exists for this system.",
);
pub const CORE_DOWNLOAD: Tr = Tr::new(
    "Le premier qui existe pour ce système sera téléchargé.",
    "The first one that exists for this system will be downloaded.",
);
pub const WITHOUT_ANY_CORE: Tr = Tr::new(
    "Sans core, la machine est importée mais ses jeux ne peuvent pas être lancés.",
    "Without a core, the machine is imported but its games cannot be started.",
);

pub fn core_missing(l: Lang, cores: &[String]) -> String {
    let cores = sanitize_core_line(&cores.join(", "));
    tr!(
        l,
        "Aucun core de cette machine n'est installé : {cores}.",
        "No core of this machine is installed: {cores}."
    )
}

/// For a machine that is replaced.
pub fn core_in_place(l: Lang, cores: &[String]) -> String {
    let cores = sanitize_core_line(&cores.join(", "));
    tr!(
        l,
        "Aucun core en place de cette machine n'est installé : {cores}.",
        "No core already there for this machine is installed: {cores}."
    )
}

/// The saves are in the folder of a core: another one starts the games without them.
pub fn other_core(
    l: Lang,
    can_install: bool,
    others: &[String],
    others_installed: bool,
    mine: &[String],
) -> String {
    const OTHERWISE: Tr = Tr::new("Sinon", "Otherwise");
    const GOING_ON: Tr = Tr::new("Si vous continuez", "If you go on");
    const ONCE_INSTALLED: Tr = Tr::new(" une fois installé", " once it is installed");
    let start = if can_install { OTHERWISE } else { GOING_ON }.get(l);
    let once = if others_installed {
        ""
    } else {
        ONCE_INSTALLED.get(l)
    };
    let others = sanitize_core_line(&others.join(", "));
    let mine = sanitize_core_line(&mine.join(", "));
    tr!(
        l,
        "{start}, ses jeux démarreront avec {others}{once}, sans retrouver leurs sauvegardes tant que {mine} n'est pas \
         réinstallé.",
        "{start}, its games will start with {others}{once}, without their saves until {mine} is installed again."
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
