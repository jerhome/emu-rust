//! Texts of the native error boxes and of the command line errors that such a box may show (design 8.2 §3.8). The box
//! is in the language of the interface; the journal and the terminal get the English version.

use std::fmt::Display;
use std::io;
use std::path::Path;

use crate::lang::{Lang, Message, Tr, tr};
use crate::ui::text::{sanitize_core_line, shown_file_name};

pub const TITLE: Tr = Tr::same("emu-rust");
pub const USE_CLI_EXECUTABLE: Tr = Tr::new(
    "Ligne de commande : utilisez emu-rust-cli.exe (dans le même dossier) pour les options, --help, --version et la commande cores.",
    "Command line: use emu-rust-cli.exe (in the same folder) for the options, --help, --version and the core commands.",
);
pub const NO_DATA_FOLDER: Tr = Tr::new(
    "dossier de données introuvable : utiliser --data-dir",
    "data folder not found: use --data-dir",
);
pub const INVALID_CORE_ID: Tr = Tr::new("identifiant de core invalide", "invalid core id");
const BUILDBOT_HINT: Tr = Tr::new(
    "Les cores officiels se téléchargent sur https://buildbot.libretro.com/nightly/ (archives .zip à décompresser, dossier correspondant à votre système, x86_64).",
    "The official cores can be downloaded from https://buildbot.libretro.com/nightly/ (.zip archives to extract, folder matching your system, x86_64).",
);

/// `option` (`--data-dir`…) names a folder the system refuses.
pub fn folder_refused(option: &str, e: &io::Error) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "{option} : chemin invalide : {e}",
            "{option}: invalid path: {e}"
        )
    })
}

/// The folders of the program cannot be created under the data folder.
pub fn data_folder_not_created(e: &io::Error) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "impossible de créer le dossier de données : {e}",
            "cannot create the data folder: {e}"
        )
    })
}

/// `--core ID` names a core that is missing or was changed.
pub fn core_not_ready(reason: &impl Display, id: &str) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "{reason}\nInstaller le core : emu-rust --install-core {id}",
            "{reason}\nInstall the core: emu-rust --install-core {id}"
        )
    })
}

/// `--core FILE`: no such file. `extension`: of the cores on this system.
pub fn core_not_found(core: &Path, extension: &str) -> Message {
    let core = shown_file_name(core);
    Message::new(|l| {
        let hint = BUILDBOT_HINT.get(l);
        tr!(
            l,
            "core introuvable : {core}\nUn core se présente sous la forme d'un fichier .{extension} sur ce système.\n{hint}",
            "core not found: {core}\nA core is a .{extension} file on this system.\n{hint}"
        )
    })
}

/// `--core FILE`: not a core of this system.
pub fn core_of_another_system(core: &Path, extension: &str) -> Message {
    let core = shown_file_name(core);
    Message::new(|l| {
        let hint = BUILDBOT_HINT.get(l);
        tr!(
            l,
            "{core} n'a pas l'extension attendue (.{extension} sur ce système).\n{hint}",
            "{core} does not have the expected extension (.{extension} on this system).\n{hint}"
        )
    })
}

/// Follows a runtime error: the core's own explanation when it refused the game and said why (design v6.0 §2.1:
/// « Unable to open CD BIOS: …/bios_CD_U.bin »), the generic advice otherwise.
/// `core_error` is untrusted: cleaned here.
pub fn failure_hint(l: Lang, extension: &str, core_error: Option<&str>) -> String {
    let said = core_error.map(sanitize_core_line).filter(|e| !e.is_empty());
    match said {
        Some(e) => tr!(
            l,
            "Le core a refusé le jeu : {e}",
            "The core refused the game: {e}"
        ),
        None => {
            let hint = BUILDBOT_HINT.get(l);
            tr!(
                l,
                "Vérifiez que le core est compilé pour ce système et cette architecture (.{extension}, x86_64) et que la ROM convient à ce core.\n{hint}",
                "Check that the core is built for this system and architecture (.{extension}, x86_64) and that the ROM suits this core.\n{hint}"
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_the_core_replace_the_generic_advice() {
        let said = Some("Unable to open CD BIOS: /s/bios_CD_U.bin\u{1b}[2J");
        assert_eq!(
            failure_hint(Lang::Fr, "so", said),
            "Le core a refusé le jeu : Unable to open CD BIOS: /s/bios_CD_U.bin [2J"
        );
        assert_eq!(
            failure_hint(Lang::En, "so", said),
            "The core refused the game: Unable to open CD BIOS: /s/bios_CD_U.bin [2J"
        );
        for l in [Lang::Fr, Lang::En] {
            let generic = failure_hint(l, "so", None);
            assert!(generic.contains("(.so, x86_64)"), "{generic}");
            assert_eq!(failure_hint(l, "so", Some(" \n")), generic);
        }
    }

    #[test]
    fn bidi_and_format_characters_are_removed() {
        let hint = failure_hint(Lang::En, "so", Some("a\u{202E}b\u{2066}c"));
        assert!(!hint.contains('\u{202E}') && !hint.contains('\u{2066}'));
    }

    #[test]
    fn a_core_is_named_without_its_folder() {
        let core = Path::new("some-folder").join("puae.so");
        for error in [
            core_not_found(&core, "so"),
            core_of_another_system(&core, "so"),
        ] {
            for text in [error.shown(Lang::Fr), error.shown(Lang::En)] {
                assert!(text.contains("puae.so"), "{text}");
                assert!(!text.contains("some-folder"), "{text}");
            }
        }
    }
}
