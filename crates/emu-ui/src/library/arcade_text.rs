//! Texts of the arcade games (design v8.5 sections 7 and 8).

use emu_library::{ArcadeCheck, ArcadeStatus};

use super::arcade::CoreOffer;
use super::arcade_samples::SamplesError;
use crate::lang::{Lang, Tr, tr};
use crate::ui::text::sanitize_core_text;

pub(crate) const NO_7Z: Tr = Tr::new(
    "Ce core ne lit pas les .7z. Refaites un .zip du même nom.",
    "This core cannot read .7z files. Make a .zip with the same name instead.",
);

/// Mark of a card: what the core that plays the game does not find. What is not known is never marked.
pub(super) fn mark(status: ArcadeStatus) -> Option<Tr> {
    Some(match status {
        ArcadeStatus::BiosMissing => Tr::new("BIOS absent", "missing BIOS"),
        ArcadeStatus::ParentMissing => Tr::new("jeu parent absent", "missing parent game"),
        ArcadeStatus::OtherVersion => Tr::new("autre version", "other version"),
        ArcadeStatus::HardDisk => Tr::new("non pris en charge", "not supported"),
        ArcadeStatus::BadName => Tr::new("nom à corriger", "wrong file name"),
        ArcadeStatus::Unchecked | ArcadeStatus::Complete | ArcadeStatus::Unknown => return None,
    })
}

pub(super) const INCOMPLETE_TITLE: Tr = Tr::new(
    "Ce jeu risque de ne pas démarrer",
    "This game may not start",
);

/// Names of files shown in a dialog; there may be twenty.
const MAX_NAMES: usize = 8;

/// What is missing, before the launch of a game that has a [`mark`].
pub(super) fn incomplete(l: Lang, game: &str, core: &str, check: &ArcadeCheck) -> String {
    let (game, core) = (sanitize_core_text(game), sanitize_core_text(core));
    let names = check
        .missing
        .iter()
        .take(MAX_NAMES)
        .map(|n| sanitize_core_text(n));
    let mut files = names.collect::<Vec<_>>().join(", ");
    if check.missing.len() > MAX_NAMES {
        files.push('…');
    }
    match check.status {
        ArcadeStatus::HardDisk => tr!(
            l,
            "« {game} » a besoin de l'image d'un disque dur (CHD). Ces jeux ne sont pas pris en charge.",
            "\"{game}\" needs a hard disk image (CHD). These games are not supported."
        ),
        ArcadeStatus::BiosMissing => tr!(
            l,
            "« {game} » a besoin d'un BIOS, absent ou incomplet pour {core} : {files}. Copiez-le dans le dossier du \
             jeu, puis lancez un scan.",
            "\"{game}\" needs a BIOS, which is missing or incomplete for {core}: {files}. Copy it into the folder of \
             the game, then scan."
        ),
        ArcadeStatus::ParentMissing => tr!(
            l,
            "« {game} » a besoin des fichiers d'un autre jeu, que {core} ne trouve pas : {files}. Copiez-les dans le \
             dossier du jeu, puis lancez un scan.",
            "\"{game}\" needs the files of another game, which {core} cannot find: {files}. Copy them into the folder \
             of the game, then scan."
        ),
        ArcadeStatus::BadName => tr!(
            l,
            "{core} attend un nom en minuscules : {files}. Renommez le fichier.",
            "{core} expects a name in lower case: {files}. Rename the file."
        ),
        // FinalBurn Neo does without files that its list does not call optional.
        _ => tr!(
            l,
            "Des fichiers de « {game} » sont absents ou diffèrent de ceux que {core} attend : {files}. Le jeu peut \
             quand même marcher.",
            "Some files of \"{game}\" are missing or differ from those {core} expects: {files}. The game may still \
             work."
        ),
    }
}

pub(super) const LAUNCH_WITH: Tr = Tr::new("Lancer avec…", "Launch with…");
/// Key of the selected game, under the grid.
pub(super) const LAUNCH_WITH_KEY: Tr = Tr::new("C : lancer avec…", "C: launch with…");
pub(super) const KEEP: Tr = Tr::new("Retenir pour ce jeu", "Remember for this game");
pub(super) const SEPARATE_SAVES: Tr = Tr::new(
    "Chaque core a ses propres sauvegardes : celles faites avec un core ne sont pas reprises par un autre.",
    "Each core has its own saves: those made with one core are not used by another.",
);
pub(super) const OFFER_TITLE: Tr =
    Tr::new("Un autre core pour ce jeu", "Another core for this game");
pub(super) const ADD_AND_LAUNCH: Tr = Tr::new("Ajouter et lancer", "Add and launch");
pub(super) const INSTALL_AND_LAUNCH: Tr = Tr::new("Installer et lancer", "Install and launch");

/// The button of the core that can start the game now.
pub(super) fn launch_with_core(l: Lang, core: &str) -> String {
    let core = sanitize_core_text(core);
    tr!(l, "Lancer avec {core}", "Launch with {core}")
}

pub(super) fn automatic(l: Lang, core: &str) -> String {
    let core = sanitize_core_text(core);
    tr!(l, "Choix automatique : {core}", "Automatic choice: {core}")
}

/// One core of « Lancer avec… ». `status`: `None` for a core without a list, of which nothing is said.
pub(super) fn core_line(
    l: Lang,
    core: &str,
    status: Option<ArcadeStatus>,
    installed: bool,
    kept: bool,
) -> String {
    let result = status.map(|status| {
        mark(status).unwrap_or(match status {
            ArcadeStatus::Complete => Tr::new("tous les fichiers", "all files present"),
            ArcadeStatus::Unknown => Tr::new("jeu absent de sa liste", "game not in its list"),
            _ => Tr::new("fichiers non contrôlés", "files not checked"),
        })
    });
    let to_install = (!installed).then_some(Tr::new("à installer", "to install"));
    let kept = kept.then_some(Tr::new("retenu", "remembered"));
    let parts = [result, to_install, kept].into_iter().flatten();
    let parts = parts.map(|t| t.get(l)).collect::<Vec<_>>().join(", ");
    let core = sanitize_core_text(core);
    if parts.is_empty() {
        core
    } else {
        tr!(l, "{core} : {parts}", "{core}: {parts}")
    }
}

/// A core that cannot start `game` at once.
pub(super) fn offer(l: Lang, game: &str, core: &str, offer: CoreOffer) -> String {
    let (game, core) = (sanitize_core_text(game), sanitize_core_text(core));
    let mut text = if offer.complete {
        tr!(
            l,
            "{core} trouve tous les fichiers de « {game} ». ",
            "{core} finds every file of \"{game}\". "
        )
    } else {
        String::new()
    };
    text.push_str(&match (offer.installed, offer.joins) {
        (false, false) => tr!(l, "{core} n'est pas installé.", "{core} is not installed."),
        (false, true) => tr!(
            l,
            "Ce core n'est ni installé, ni dans la machine d'arcade.",
            "This core is neither installed nor in the arcade machine."
        ),
        _ => tr!(
            l,
            "Ce core est installé, mais n'est pas dans la machine d'arcade.",
            "This core is installed, but not in the arcade machine."
        ),
    });
    text
}

pub(super) const FILE_CHECK: Tr = Tr::new("Contrôle des fichiers :", "File check:");

/// The files of the game were not compared with the list of `core`.
pub(super) fn not_checked(l: Lang, core: &str) -> String {
    let core = sanitize_core_text(core);
    tr!(
        l,
        "{core} n'a pas pu contrôler les fichiers : l'archive est illisible, sa liste n'est pas encore là, ou ce core \
         ne lit pas ce format.",
        "{core} could not check the files: the archive cannot be read, its list is not there yet, or this core does \
         not read this format."
    )
}

/// `file`: the name of the archive.
pub(super) fn not_listed(l: Lang, file: &str, core: &str) -> String {
    let (file, core) = (sanitize_core_text(file), sanitize_core_text(core));
    tr!(
        l,
        "{file} n'est pas dans la liste de {core} : ses fichiers ne sont pas contrôlés. Le jeu peut démarrer quand \
         même.",
        "{file} is not in the list of {core}: its files are not checked. The game may start anyway."
    )
}

pub(super) fn poor(l: Lang, core: &str) -> String {
    let core = sanitize_core_text(core);
    tr!(
        l,
        "D'après sa liste, {core} émule mal ce jeu.",
        "According to its list, {core} does not emulate this game well."
    )
}

pub(super) fn sounds(l: Lang, name: &str, present: bool) -> String {
    let name = sanitize_core_text(name);
    if present {
        tr!(
            l,
            "Sons à part : présents ({name}.zip)",
            "Separate sounds: present ({name}.zip)"
        )
    } else {
        tr!(
            l,
            "Sons à part : absents ({name}.zip). Le jeu démarre sans eux.",
            "Separate sounds: missing ({name}.zip). The game starts without them."
        )
    }
}

pub(super) const ADD_SOUNDS: Tr = Tr::new("Ajouter les sons…", "Add the sounds…");
pub(super) const SOUNDS_CHOOSING: Tr = Tr::new(
    "Choisissez le fichier dans la fenêtre du système.",
    "Choose the file in the window of the system.",
);
pub(super) const SOUNDS_COPYING: Tr = Tr::new("Copie des sons…", "Copying the sounds…");
pub(super) const SOUNDS_ADDED: Tr = Tr::new("Les sons ont été ajoutés.", "The sounds were added.");
pub(super) const REPLACE: Tr = Tr::new("Remplacer", "Replace");

pub(super) fn sounds_there(l: Lang, file: &str) -> String {
    let file = sanitize_core_text(file);
    tr!(
        l,
        "{file} est déjà là. Le remplacer ?",
        "{file} is already there. Replace it?"
    )
}

pub(super) fn sounds_refused(l: Lang, error: &SamplesError) -> String {
    match error {
        SamplesError::WrongName { expected } => {
            let expected = sanitize_core_text(expected);
            tr!(
                l,
                "Ce fichier porte un autre nom : il faut « {expected} ».",
                "This file has another name: \"{expected}\" is needed."
            )
        }
        SamplesError::NotAnArchive => tr!(
            l,
            "Ce fichier n'est pas une archive .zip lisible.",
            "This file is not a readable .zip archive."
        ),
        SamplesError::TooLarge => tr!(
            l,
            "Fichier trop gros : 256 Mio au plus.",
            "File too large: 256 MiB at most."
        ),
        SamplesError::Exists => tr!(l, "Le fichier est déjà là.", "The file is already there."),
        SamplesError::Io(why) => tr!(
            l,
            "Les sons n'ont pas pu être copiés : {why}",
            "The sounds could not be copied: {why}"
        ),
    }
}
