//! User-facing strings of the first-run wizard.

use crate::lang::{Lang, Tr, plural, tr};
use crate::library::text::TAB_PADS;

pub const TITLE: Tr = Tr::new("Bienvenue dans emu-rust", "Welcome to emu-rust");
pub const RELAUNCH: Tr = Tr::new(
    "Relancer l'assistant de premier lancement",
    "Run the setup wizard again",
);
pub const QUIT: Tr = Tr::new("Quitter l'assistant", "Quit the wizard");
pub const SKIP: Tr = Tr::new("Passer", "Skip");
pub const NEXT: Tr = Tr::new("Suivant", "Next");
pub const START: Tr = Tr::new("Commencer", "Start");
pub const FINISH: Tr = Tr::new("Terminer", "Finish");
pub const HELP: Tr = Tr::new("Aide", "Help");
pub const KEYS_HINT: Tr = Tr::new(
    "Tab ou flèches : se déplacer · Entrée : valider · Échap : étape précédente · F1 : aide",
    "Tab or arrow keys: move · Enter: select · Esc: previous step · F1: help",
);

pub const STEP_WELCOME: Tr = Tr::new("Bienvenue", "Welcome");
pub const STEP_ROMS: Tr = Tr::new("Dossier des ROMs", "ROM folder");
pub const STEP_CORES: Tr = Tr::same("Cores");
pub const STEP_CONTROLS: Tr = Tr::new("Commandes", "Controls");

pub fn step_counter(l: Lang, n: usize, total: usize) -> String {
    tr!(l, "Étape {n} sur {total}", "Step {n} of {total}")
}

// ---- 1. welcome ----------------------------------------------------------------------------------------------

pub const WELCOME: Tr = Tr::new(
    "Quelques réglages pour commencer : le dossier de vos jeux, les cores qui les font tourner, puis les commandes. \
     Chaque étape peut être passée et l'assistant se relance depuis Réglages.",
    "A few settings to get started: your ROM folder, the cores that run your games, then the controls. You can skip \
     any step, and run this wizard again from Settings.",
);
pub const WELCOME_LEGAL: Tr = Tr::new(
    "emu-rust ne télécharge jamais de jeu ni de BIOS commercial : vous fournissez vos fichiers.",
    "emu-rust never downloads games or commercial BIOS files: you provide your own.",
);

// ---- 2. ROM folder -------------------------------------------------------------------------------------------

pub const ROMS_INTRO: Tr = Tr::new(
    "Choisissez le dossier qui contient vos jeux (sous-dossiers compris). Il est seulement lu : rien n'y est modifié.",
    "Choose the folder that contains your games (subfolders included). It is only read: nothing in it is changed.",
);
pub const ROMS_FIXED: Tr = Tr::new(
    "Ce dossier est toujours analysé lui aussi :",
    "This folder is always scanned too:",
);
pub const ROMS_CHOOSE: Tr = Tr::new("Choisir le dossier…", "Choose the folder…");
pub const ROMS_DIALOG_TITLE: Tr = Tr::new("Dossier des ROMs", "ROM folder");
pub const ROMS_DIALOG_OPEN: Tr = Tr::new(
    "Fenêtre de choix du dossier ouverte…",
    "The folder window is open…",
);
pub const ROMS_USE_THIS: Tr = Tr::new("Utiliser ce dossier", "Use this folder");
pub const ROMS_TYPED_HINT: Tr = Tr::new(
    "ou saisissez le chemin du dossier",
    "or type the path of the folder",
);
pub const ROMS_ADD: Tr = Tr::new("Ajouter", "Add");
pub const ROMS_SCAN_WAIT: Tr = Tr::new("Recherche des jeux…", "Looking for games…");

pub fn roms_folder(l: Lang, path: &str) -> String {
    tr!(l, "Dossier : {path}", "Folder: {path}")
}

pub fn roms_not_a_folder(l: Lang, path: &str) -> String {
    tr!(
        l,
        "Dossier introuvable : {path}. Vérifiez le chemin ou choisissez-le avec le bouton.",
        "Folder not found: {path}. Check the path, or choose it with the button."
    )
}

const ROMS_NONE: Tr = Tr::new(
    "Aucun jeu reconnu pour l'instant. Vérifiez le dossier (formats acceptés : voir l'Aide), ou passez : vous \
     pourrez l'ajouter dans Réglages > Jeux.",
    "No game recognized yet. Check the folder (see Help for the accepted formats), or skip: you can add it later in \
     Settings > Games.",
);

pub fn roms_found(l: Lang, games: usize, systems: usize) -> String {
    match games {
        0 => ROMS_NONE.get(l).to_owned(),
        1 => tr!(l, "1 jeu trouvé.", "1 game found."),
        n => tr!(
            l,
            "{n} jeux trouvés pour {systems} système{s}.",
            "{n} games found for {systems} system{s}.",
            s = plural(l, systems as u64)
        ),
    }
}

// ---- 3. cores ------------------------------------------------------------------------------------------------

pub const CORES_INTRO: Tr = Tr::new(
    "Un core est le programme qui fait tourner les jeux d'un système. Cochez ceux à installer ; ils viennent du \
     serveur officiel libretro (buildbot).",
    "A core is the program that runs the games of a system. Check the ones to install; they come from the official \
     libretro server (buildbot).",
);
pub const CORES_NO_GAMES: Tr = Tr::new(
    "Aucun jeu trouvé : pas de core à proposer. Vous pourrez en installer plus tard depuis la page Cores.",
    "No game found, so no core to suggest. You can install some later from the Cores screen.",
);
pub const CORES_NO_MANAGER: Tr = Tr::new(
    "Gestionnaire de cores indisponible sur cette plate-forme : passez cette étape.",
    "The core manager is not available on this platform: skip this step.",
);
pub const CORES_OPEN_PAGE: Tr = Tr::new("Ouvrir la page Cores", "Open the Cores screen");
pub const CORES_RETRY: Tr = Tr::new("Réessayer", "Retry");
pub const CORES_NOTE: Tr = Tr::new(
    "Seuls les cores sont téléchargés, jamais de jeu ni de BIOS. Rien ne part sans votre clic.",
    "Only cores are downloaded, never games or BIOS files. Nothing starts without your click.",
);
pub const CORES_INSTALLED: Tr = Tr::new("installé", "installed");
pub const CORES_QUEUED: Tr = Tr::new("en attente du catalogue…", "waiting for the catalog…");
pub const CORES_DOWNLOADING: Tr = Tr::new("téléchargement…", "downloading…");
pub const CORES_UNKNOWN: Tr = Tr::new(
    "aucun core connu pour ce système",
    "no known core for this system",
);
pub const CORES_CAPTURE: Tr = Tr::new(
    "Téléchargement désactivé dans ce mode.",
    "Downloads are turned off in this mode.",
);

pub fn cores_install(l: Lang, n: usize) -> String {
    tr!(l, "Installer la sélection ({n})", "Install selected ({n})")
}

pub fn cores_row(system: &str, core: &str) -> String {
    format!("{system} — {core}")
}

pub fn cores_offline(l: Lang, e: &str) -> String {
    tr!(
        l,
        "Serveur des cores injoignable ({e}). Vérifiez la connexion puis « Réessayer », ou installez-les plus tard \
         depuis la page Cores.",
        "The core server cannot be reached ({e}). Check your connection and use \"Retry\", or install the cores \
             later from the Cores screen."
    )
}

pub fn cores_failed(l: Lang, e: &str) -> String {
    tr!(l, "échec : {e}", "failed: {e}")
}

// ---- 4. controls ---------------------------------------------------------------------------------------------

pub const KEYBOARD_TITLE: Tr = Tr::new("Clavier", "Keyboard");
pub const KEYBOARD_ROWS: [(Tr, Tr); 6] = [
    (
        Tr::new("Flèches ou ZQSD", "Arrow keys or WASD"),
        Tr::new("croix de la manette", "D-pad of the controller"),
    ),
    (
        Tr::new("Entrée / Maj droite", "Enter / Right Shift"),
        Tr::same("Start / Select"),
    ),
    (
        Tr::new("Échap", "Esc"),
        Tr::new(
            "menu du jeu (touches, sauvegardes, quitter)",
            "game menu (keys, save states, quit)",
        ),
    ),
    (
        Tr::new("F2 / F4 ou Ctrl+S / Ctrl+L", "F2 / F4 or Ctrl+S / Ctrl+L"),
        Tr::new("sauvegarder / charger l'état", "save / load the state"),
    ),
    (
        Tr::new("Espace (maintenu)", "Space (held)"),
        Tr::new("avance rapide", "fast-forward"),
    ),
    (
        Tr::new("F1, ? ou Ctrl+H", "F1, ? or Ctrl+H"),
        Tr::new("aide", "help"),
    ),
];
pub const KEYBOARD_CHANGE: Tr = Tr::new(
    "Pour changer les touches : menu du jeu, puis configuration des touches.",
    "To change the keys: game menu, then key bindings.",
);

pub fn host_key(l: Lang, key: &str) -> String {
    tr!(
        l,
        "Ordinateurs (Atari ST, Amiga, DOS…) : touche hôte « {key} », seule pour le menu, maintenue avec une lettre \
         pour les raccourcis.",
        "Computers (Atari ST, Amiga, DOS…): host key \"{key}\", alone for the menu, held with a letter for the \
         shortcuts."
    )
}

pub const PAD_TITLE: Tr = Tr::new("Manette", "Controller");
pub fn pad_disabled(l: Lang) -> String {
    let tab = TAB_PADS.get(l);
    tr!(
        l,
        "Manettes désactivées : réactivez-les dans Réglages > {tab}.",
        "Controllers are turned off: turn them on in Settings > {tab}."
    )
}

pub fn pad_none(l: Lang) -> String {
    let tab = TAB_PADS.get(l);
    tr!(
        l,
        "Aucune manette détectée. Branchez-la maintenant, ou configurez-la plus tard dans Réglages > {tab}.",
        "No controller detected. Plug one in now, or set it up later in Settings > {tab}."
    )
}

pub const PAD_CONFIGURE: Tr = Tr::new("Configurer", "Set up");

pub fn pad_note(l: Lang) -> String {
    let configure = PAD_CONFIGURE.get(l);
    tr!(
        l,
        "Une DualShock 4 fonctionne sans réglage. « {configure} » apprend les boutons d'une autre manette.",
        "A DualShock 4 works without any setup. \"{configure}\" learns the buttons of another controller."
    )
}

pub const JOURNAL_REMINDER: Tr = Tr::new(
    "En bas de chaque écran, le bouton « Journal » montre les messages techniques, à copier pour signaler un problème.",
    "At the bottom of every screen, the \"Log\" button shows the technical messages, to copy when you report a problem.",
);
pub const BIOS_REMINDER: Tr = Tr::new(
    "Certains systèmes demandent un BIOS que vous fournissez : la bibliothèque le signale sur le jeu concerné, avec la \
     marche à suivre.",
    "Some systems need a BIOS that you provide: the library points out the games concerned and tells you what to do.",
);
