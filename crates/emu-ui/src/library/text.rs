//! User-facing strings of the library screens, in one place for a future translation.

use std::path::Path;

use emu_library::{DefinitionError, ScanReport};

use super::worker::{DatProgress, DatSummary, ListCount};
use crate::lang::{Lang, Tr, plural, tr};

/// Untrusted text (game titles and names from DAT files, `.info` contents): bounded, no control characters.
fn clean(s: &str) -> String {
    crate::ui::text::sanitize_core_text(s)
}

fn clean_list(items: &[String]) -> String {
    items
        .iter()
        .map(|s| clean(s))
        .collect::<Vec<_>>()
        .join(", ")
}

pub const SEARCH_HINT: Tr = Tr::new("Rechercher (/ ou Ctrl+F)", "Search (/ or Ctrl+F)");
pub const ALL_SYSTEMS: Tr = Tr::new("Tous", "All");
pub const VIEW_ALL: Tr = Tr::new("Tous les jeux", "All games");
pub const VIEW_FAVORITES: Tr = Tr::new("Favoris", "Favorites");
pub const VIEW_RECENT: Tr = Tr::new("Récents", "Recent");
pub const SORT_TITLE: Tr = Tr::new("Tri : titre", "Sort: title");
pub const SORT_LAST_PLAYED: Tr = Tr::new("Tri : récents", "Sort: recent");

pub const FIRMWARE_IMPORT: Tr = Tr::new("Importer…", "Import…");
pub const FIRMWARE_STATE_MISSING: Tr = Tr::new("absent", "missing");
pub const FIRMWARE_STATE_WRONG: Tr = Tr::new(
    "présent, empreinte inattendue (autre version)",
    "present, unexpected hash (another version)",
);
pub const FIRMWARE_STATE_UNVERIFIED: Tr = Tr::new(
    "présent, non vérifié (empreinte inconnue)",
    "present, not verified (unknown hash)",
);
pub const FIRMWARE_STATE_UNREADABLE: Tr = Tr::new("illisible", "unreadable");
pub const FIRMWARE_STATE_OK: Tr = Tr::new("présent", "present");

/// One file of the banner: « gba_bios.bin : absent. Écran de démarrage… ». `benefit` comes from `cores.toml`.
pub fn firmware_advice_line(l: Lang, file: &str, state: Tr, benefit: &str) -> String {
    let state = state.get(l);
    tr!(
        l,
        "{} : {state}. {}",
        "{}: {state}. {}",
        clean(file),
        clean(benefit)
    )
}

/// Banner of the selected game (design v7.1 point 5): `names` are the missing files (alternatives when several),
/// `required`: the core cannot run the game without one of them.
pub fn firmware_advice(l: Lang, names: &[String], required: bool) -> String {
    let verb = if required {
        Tr::new("exige", "needs")
    } else {
        Tr::new("fonctionne mieux avec", "works better with")
    };
    let files = if names.len() > 1 {
        tr!(
            l,
            "l'un de ces fichiers : {}",
            "one of these files: {}",
            clean_list(names)
        )
    } else {
        clean_list(names)
    };
    tr!(
        l,
        "Ce core {verb} un fichier d'origine que vous devez fournir vous-même ({files}). \
         emu-rust ne le télécharge pas : copiez-le depuis votre propre matériel.",
        "This core {verb} an original file that you must provide yourself ({files}). \
         emu-rust does not download it: copy it from your own hardware.",
        verb = verb.get(l)
    )
}

pub const SCAN: Tr = Tr::new("Scanner", "Scan");
pub const SCAN_CANCEL: Tr = Tr::new("Arrêter le scan", "Stop the scan");
pub const CORES: Tr = Tr::same("Cores");
pub const SETTINGS: Tr = Tr::new("Réglages", "Settings");
pub const QUIT: Tr = Tr::new("Quitter", "Quit");
pub const NOTE_32X: Tr = Tr::new(
    "CD Mega CD 32X : lancé avec le core picodrive (BIOS Mega CD requis, BIOS 32X intégrés au core).",
    "Mega CD 32X disc: launched with the picodrive core (Mega CD BIOS required, 32X BIOS files built into the core).",
);
pub const HOME_HINT: Tr = Tr::new(
    "Flèches : choisir un jeu · Entrée : jouer · F : favori · I : infos · V : volet · / : rechercher · \
         Tab : barre du haut · Échap : effacer la recherche",
    "Arrow keys: choose a game · Enter: play · F: favorite · I: info · V: pane · /: search · Tab: top bar · \
         Esc: clear the search",
);

pub const EMPTY_LIBRARY: Tr = Tr::new("Aucun jeu dans la bibliothèque.", "No game in the library.");
pub const EMPTY_ADD_FOLDER: Tr = Tr::new(
    "Ouvrir les réglages des dossiers",
    "Open the folder settings",
);
pub const EMPTY_SCAN: Tr = Tr::new("Scanner maintenant", "Scan now");
pub const EMPTY_NO_FILES: Tr = Tr::new(
    "Aucun jeu trouvé dans les dossiers scannés.",
    "No game found in the scanned folders.",
);
pub const EMPTY_NO_FILES_HINT: Tr = Tr::new(
    "Formats reconnus : .zip, .7z, .sfc, .smc, .nes, .gb, .gbc, .gba, .md, .sms, .gg, .n64, .iso, \
         .cue, .chd, .adf, .d64… Vérifiez le dossier, puis rescannez.",
    "Recognized formats: .zip, .7z, .sfc, .smc, .nes, .gb, .gbc, .gba, .md, .sms, .gg, .n64, .iso, \
         .cue, .chd, .adf, .d64… Check the folder, then scan again.",
);
pub const EMPTY_RESCAN: Tr = Tr::new("Rescanner", "Scan again");
pub const NO_MATCH: Tr = Tr::new(
    "Aucun jeu ne correspond aux filtres.",
    "No game matches the filters.",
);
pub const NO_MATCH_HINT: Tr = Tr::new(
    "Essayez d'autres mots ou retirez le filtre.",
    "Try other words or remove the filter.",
);
pub const NO_MATCH_CLEAR: Tr = Tr::new("Effacer le filtre", "Clear the filter");
pub const EMPTY_FAVORITES: Tr = Tr::new("Aucun favori pour l'instant.", "No favorites yet.");
pub const EMPTY_FAVORITES_HINT: Tr = Tr::new(
    "Sélectionnez un jeu dans « Tous » et appuyez sur F pour l'ajouter.",
    "Select a game in \"All games\" and press F to add it.",
);
pub const EMPTY_RECENT: Tr = Tr::new("Aucun jeu lancé récemment.", "No game launched recently.");
pub const EMPTY_RECENT_HINT: Tr = Tr::new(
    "Lancez un jeu : il apparaîtra ici.",
    "Launch a game: it will show up here.",
);
pub const EMPTY_CORES_HINT: Tr = Tr::new(
    "Il faut aussi un core par système : installez-les depuis l'écran Cores.",
    "You also need one core per system: install them from the Cores screen.",
);
pub const EMPTY_CORES_BUTTON: Tr = Tr::new("Ouvrir l'écran Cores", "Open the Cores screen");
pub const LAUNCH_FIX: Tr = Tr::new(
    "Vérifiez que le fichier existe et que le core est installé (écran Cores), puis réessayez.",
    "Check that the file exists and that the core is installed (Cores screen), then try again.",
);
pub const NO_DAT: Tr = Tr::new(
    "Aucune base de jeux (DAT) importée : les jeux portent le nom de leur fichier. Réglages › \
         Jeux › Mettre à jour la base (DAT).",
    "No game database (DAT) imported: games are named after their files. Settings › Games › \
         Update the database (DAT).",
);
pub const DB_UNAVAILABLE: Tr = Tr::new(
    "Bibliothèque indisponible : les jeux ne peuvent pas être listés. Relancez l'application ; si \
         cela persiste, consultez le Journal (Réglages).",
    "Library unavailable: the games cannot be listed. Restart the application; if this persists, see \
         the Log (Settings).",
);
pub const COVERS_DISABLED: Tr = Tr::new(
    "Jaquettes : téléchargement désactivé (seules les jaquettes déjà en cache s'affichent).",
    "Covers: download turned off (only the covers already in the cache are shown).",
);
pub const COVERS_ENABLE: Tr = Tr::new(
    "Activer le téléchargement des jaquettes",
    "Turn on the download of covers",
);
pub fn covers_offline(l: Lang) -> String {
    let tab = crate::ui::tabs::SettingsTab::Covers.label().get(l);
    tr!(
        l,
        "Jaquettes : hors ligne (cache seulement). Pour réessayer : Réglages › {tab} › « {} ».",
        "Covers: offline (cache only). To retry: Settings › {tab} › \"{}\".",
        COVERS_RETRY.get(l)
    )
}
pub const COVERS_NO_SOURCE: Tr = Tr::new(
    "Jaquettes : aucune source utilisable (sources désactivées ou identifiants refusés).",
    "Covers: no usable source (sources turned off or credentials refused).",
);
pub const COVERS_UNAVAILABLE: Tr = Tr::new(
    "Jaquettes : indisponibles (file de téléchargement arrêtée).",
    "Covers: not available (the download queue has stopped).",
);
pub const COVERS_RETRY: Tr = Tr::new(
    "Rechercher à nouveau les jaquettes absentes",
    "Search again for missing covers",
);
pub const COVERS_RETRY_DONE: Tr = Tr::new(
    "Les jaquettes absentes vont être recherchées à nouveau.",
    "The missing covers will be searched for again.",
);
pub const COVER_RESET: Tr = Tr::new("Réinitialiser la jaquette", "Reset cover");
pub const COVER_RESET_DONE: Tr = Tr::new(
    "Jaquette réinitialisée : nouvelle recherche en cours.",
    "Cover reset: searching again.",
);
pub const COVERS_RESET_ALL: Tr = Tr::new("Réinitialiser toutes les jaquettes", "Reset all covers");
pub const COVERS_RESET_ALL_ASK: Tr = Tr::new(
    "Oublier toutes les jaquettes (fichiers en cache compris) et les rechercher à nouveau ?",
    "Forget all covers (files in the cache included) and search for them again?",
);
pub const COVERS_RESET_ALL_YES: Tr = Tr::new("Oui, tout réinitialiser", "Yes, reset all");
pub const COVERS_RESET_ALL_NO: Tr = Tr::new("Annuler", "Cancel");
pub const COVERS_RESET_ALL_DONE: Tr = Tr::new(
    "Toutes les jaquettes ont été réinitialisées : nouvelle recherche en cours.",
    "All covers were reset: searching again.",
);
pub const DAT_OFFER_TITLE: Tr = Tr::new("Base de jeux", "Game database");
pub const DAT_OFFER: Tr = Tr::new(
    "Aucune base d'identification (DAT No-Intro) n'est installée : les jeux portent le nom de leur fichier et les \
     jaquettes sont plus rarement trouvées. Télécharger les DAT depuis libretro-database (quelques Mio, une fois) \
     ?",
    "No identification database (No-Intro DAT) is installed: games keep the name of their file, and covers are \
     found less often. Download the DATs from libretro-database (a few MiB, once)?",
);
pub const DAT_OFFER_YES: Tr = Tr::new("Télécharger", "Download");
pub const DAT_OFFER_LATER: Tr = Tr::new("Plus tard", "Later");

pub const LAUNCH_INSTALL_TITLE: Tr = Tr::new("Core manquant", "Missing core");
pub const LAUNCH_INSTALL: Tr = Tr::new("Installer", "Install");
pub const LAUNCH_CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const LAUNCH_ANYWAY: Tr = Tr::new("Lancer quand même", "Launch anyway");
pub const LAUNCH_FIRMWARE_TITLE: Tr = Tr::new("BIOS manquant", "Missing BIOS");
pub const LAUNCH_REINSTALL: Tr = Tr::new("Réinstaller", "Reinstall");
pub const LAUNCH_FAILED_TITLE: Tr = Tr::new("Lancement impossible", "Cannot launch");
pub const OK: Tr = Tr::same("OK");
pub const NO_MANAGER: Tr = Tr::new(
    "Gestionnaire de cores indisponible sur cette plate-forme : lancer avec --core et --rom.",
    "The core manager is not available on this platform: launch with --core and --rom.",
);
pub const FIRMWARE_NOTE: Tr = Tr::new(
    "Les BIOS ne sont jamais téléchargés : copiez-les dans le dossier des BIOS.",
    "BIOS files are never downloaded: copy them into the BIOS folder.",
);

pub const SETTINGS_TITLE: Tr = Tr::new("Réglages de la bibliothèque", "Library settings");
pub const SAVE: Tr = Tr::new("Enregistrer", "Save");
pub const SAVED: Tr = Tr::new("Réglages enregistrés.", "Settings saved.");
pub const LOCKED: Tr = Tr::new(
    "config.toml est invalide : les réglages valent pour cette session mais ne sont pas enregistrés.",
    "config.toml is invalid: settings apply to this session but are not saved.",
);
pub const ROOTS: Tr = Tr::new("Dossiers de ROMs", "ROM folders");
pub const ROOT_FIXED: Tr = Tr::new("(toujours scanné)", "(always scanned)");
pub const ROOT_ADD: Tr = Tr::new("Ajouter", "Add");
pub const ROOT_REMOVE: Tr = Tr::new("Retirer", "Remove");
pub const ROOT_HINT: Tr = Tr::new("Chemin d'un dossier à scanner", "Path of a folder to scan");
pub const ROOT_MISSING: Tr = Tr::new("introuvable", "not found");
pub const SCAN_ON_START: Tr = Tr::new(
    "Scanner à l'ouverture de la bibliothèque",
    "Scan when the library opens",
);
pub const SCAN_NOW: Tr = Tr::new("Scanner maintenant", "Scan now");
pub const DAT_TITLE: Tr = Tr::new(
    "Bases d'identification (DAT No-Intro)",
    "Identification databases (No-Intro DAT)",
);
pub const DAT_NONE: Tr = Tr::new("aucun DAT", "no DAT");
pub const DAT_PATH_HINT: Tr = Tr::new(
    "Chemin d'un fichier .dat (clrmamepro)",
    "Path of a .dat file (clrmamepro)",
);
pub const DAT_IMPORT: Tr = Tr::new("Importer le DAT", "Import the DAT");
pub const DAT_SYSTEM: Tr = Tr::new("Système", "System");
pub const DAT_AUTO: Tr = Tr::new("détection automatique", "automatic detection");
pub const DAT_DOWNLOAD: Tr = Tr::new("Mettre à jour la base (DAT)", "Update the database (DAT)");
pub const DAT_DOWNLOAD_NOTE: Tr = Tr::new(
    "Télécharge les DAT de libretro-database : No-Intro, Redump (CD), TOSEC et libretro (seulement s'ils ont changé).",
    "Downloads the DATs of libretro-database: No-Intro, Redump (CDs), TOSEC and libretro (only if they changed).",
);
pub const COVERS_TITLE: Tr = Tr::new("Jaquettes", "Covers");
pub const COVERS_DOWNLOAD: Tr = Tr::new("Télécharger les jaquettes", "Download covers");
pub const SOURCE_UP: Tr = Tr::new("Monter", "Move up");
pub const SOURCE_DOWN: Tr = Tr::new("Descendre", "Move down");
pub const CREDENTIALS_TITLE: Tr = Tr::new("Identifiants", "Credentials");
pub const CREDENTIALS_NOTE: Tr = Tr::new(
    "Les mots de passe ne sont jamais affichés ; ils sont enregistrés dans config.toml (lisible par vous seul).",
    "Passwords are never shown; they are saved in config.toml (only you can read it).",
);
pub const SECRET_SET: Tr = Tr::new("défini", "set");
pub const SECRET_UNSET: Tr = Tr::new("non défini", "not set");
pub const SECRET_EDIT: Tr = Tr::new("Modifier", "Edit");
pub const SECRET_CLEAR: Tr = Tr::new("Effacer", "Clear");
pub const SECRET_OK: Tr = Tr::new("Valider", "Confirm");
pub const SECRET_CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const SS_DEV_ID: Tr = Tr::new(
    "ScreenScraper : identifiant développeur",
    "ScreenScraper: developer ID",
);
pub const SS_DEV_PASSWORD: Tr = Tr::new(
    "ScreenScraper : mot de passe développeur",
    "ScreenScraper: developer password",
);
pub const SS_USER: Tr = Tr::new("ScreenScraper : utilisateur", "ScreenScraper: user name");
pub const SS_PASSWORD: Tr = Tr::new("ScreenScraper : mot de passe", "ScreenScraper: password");
pub const IGDB_CLIENT_ID: Tr = Tr::new("IGDB : client id", "IGDB: client id");
pub const IGDB_SECRET: Tr = Tr::new("IGDB : client secret", "IGDB: client secret");
pub const TAB_GAMES: Tr = Tr::new("Jeux", "Games");
pub const TAB_PADS: Tr = Tr::new("Manettes", "Controllers");
pub const TAB_STORAGE: Tr = Tr::new("Stockage", "Storage");
pub const CORES_LINK: Tr = Tr::new("Gestion des cores…", "Manage cores…");
pub const SETTINGS_HINT: Tr = Tr::new(
    "Tab / flèches : naviguer · Ctrl+Tab : onglet suivant · Entrée ou Espace : valider · Échap : retour",
    "Tab / arrow keys: move · Ctrl+Tab: next tab · Enter or Space: select · Esc: back",
);

pub fn source_name(kind: &str) -> &str {
    match kind {
        "libretro" => "libretro-thumbnails",
        "screenscraper" => "ScreenScraper",
        "igdb" => "IGDB",
        other => other,
    }
}

pub fn scan_running(l: Lang, files: u64, hashed: u64) -> String {
    tr!(
        l,
        "Scan en cours : {files} fichiers vus, {hashed} analysés…",
        "Scanning: {files} files seen, {hashed} analyzed…"
    )
}

pub fn scan_done(l: Lang, r: &ScanReport) -> String {
    let mut s = tr!(
        l,
        "Scan terminé : {} ajoutés, {} mis à jour, {} inchangés, {} retirés",
        "Scan finished: {} added, {} updated, {} unchanged, {} removed",
        r.added,
        r.updated,
        r.unchanged,
        r.removed
    );
    if !r.errors.is_empty() {
        s.push_str(&tr!(
            l,
            ", {} fichiers non lus",
            ", files skipped: {}",
            r.errors.len()
        ));
    }
    if r.unclassified > 0 {
        s.push_str(&tr!(
            l,
            ", {} fichiers non classés",
            ", unclassified files: {}",
            r.unclassified
        ));
    }
    if r.ignored_mixed_archives > 0 {
        s.push_str(&tr!(
            l,
            ", {} archives ignorées (images de deux ordinateurs différents)",
            ", archives ignored (images of two different computers): {}",
            r.ignored_mixed_archives
        ));
    }
    if !r.missing_roots.is_empty() {
        let roots: Vec<String> = r
            .missing_roots
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        s.push_str(&tr!(
            l,
            " · dossiers absents (jeux conservés) : {}",
            " · missing folders (games kept): {}",
            roots.join(", ")
        ));
    }
    if r.cautious {
        s.push_str(" · ");
        s.push_str(SCAN_CAUTIOUS.get(l));
    }
    if r.marker_failed {
        s.push_str(" · ");
        s.push_str(SCAN_MARKER_FAILED.get(l));
    }
    s
}

pub const SCAN_STOPPED: Tr = Tr::new("Scan arrêté.", "Scan stopped.");

/// Shown when the "scan in progress" marker could not be written or removed.
pub const SCAN_MARKER_FAILED: Tr = Tr::new(
    "Le fichier de suivi du scan n'a pas pu être écrit ou retiré (<base>.scanning, à côté de la \
         bibliothèque) : vérifiez les droits du dossier, sinon les scans suivants resteront prudents.",
    "The scan tracking file could not be written or removed (<database>.scanning, next to the \
         library): check the permissions of the folder, otherwise the next scans will stay cautious.",
);

/// Shown after a scan that followed an abrupt stop: nothing was purged.
pub const SCAN_CAUTIOUS: Tr = Tr::new(
    "Le scan précédent avait été interrompu : les jeux dont le fichier est absent sont conservés \
         jusqu'au prochain scan.",
    "The previous scan was interrupted: games whose file is missing are kept until the next scan.",
);

pub fn scan_failed(l: Lang, e: &str) -> String {
    let tab = TAB_GAMES.get(l);
    tr!(
        l,
        "Scan impossible : {e}. Vérifiez que le dossier existe et est lisible (Réglages › {tab} › Dossiers de \
         ROMs), puis rescannez.",
        "Cannot scan: {e}. Check that the folder exists and can be read (Settings › {tab} › ROM folders), then scan again."
    )
}

pub fn recovered(l: Lang, quarantined: &Path) -> String {
    tr!(
        l,
        "La base de la bibliothèque était endommagée : elle a été mise de côté ({}) et recréée. Favoris \
         et historique sont perdus ; un scan reconstruit la liste.",
        "The library database was damaged: it was set aside ({}) and created again. Favorites and \
         history are lost; a scan rebuilds the list.",
        quarantined
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
    )
}

pub fn db_error(l: Lang, e: &str) -> String {
    format!("{} {e}", DB_UNAVAILABLE.get(l))
}

pub fn dat_imported(l: Lang, system: &str, n: u64) -> String {
    let system = clean(system);
    tr!(
        l,
        "DAT importé pour {system} : {n} entrées.",
        "DAT imported for {system}: {n} entries."
    )
}

pub fn dat_failed(l: Lang, e: &str) -> String {
    let e = clean(e);
    let tab = TAB_GAMES.get(l);
    tr!(
        l,
        "Import du DAT impossible : {e}. Vérifiez le fichier ou votre connexion, puis réessayez (Réglages › {tab} › Bases d'identification).",
        "Cannot import the DAT: {e}. Check the file or your connection, then try again (Settings › {tab} › Identification databases)."
    )
}

pub fn dat_unknown_system(l: Lang, name: &str) -> String {
    let name = clean(name);
    tr!(
        l,
        "Système du DAT « {name} » non reconnu : choisissez-le avant d'importer.",
        "System of the DAT \"{name}\" not recognized: choose it before importing."
    )
}

/// `date`: `YYYY-MM-DD HH:MM`.
pub fn dat_info(l: Lang, entries: u64, date: &str) -> String {
    let at = date.replacen(' ', " at ", 1);
    tr!(
        l,
        "{entries} entrées, importé le {date}",
        "{entries} entries, imported on {at}"
    )
}

pub fn install_question(l: Lang, core: &str, game: &str) -> String {
    let (core, game) = (clean(core), clean(game));
    tr!(
        l,
        "Aucun core installé ne lance « {game} ». Installer le core recommandé « {core} » ? L'écran \
         Cores affiche la progression ; relancez le jeu ensuite.",
        "No installed core launches \"{game}\". Install the recommended core \"{core}\"? The Cores \
         screen shows the progress; launch the game again afterwards."
    )
}

pub fn install_question_32x(l: Lang, core: &str, game: &str) -> String {
    let (core, game) = (clean(core), clean(game));
    tr!(
        l,
        "« {game} » est un CD Mega CD 32X : seul le core « {core} » émule la 32X (genesis_plus_gx ne \
         lance que le Mega CD). Installer « {core} » ? L'écran Cores affiche la progression ; relancez \
         le jeu ensuite.",
        "\"{game}\" is a Mega CD 32X disc: only the core \"{core}\" emulates the 32X (genesis_plus_gx \
         only launches the Mega CD). Install \"{core}\"? The Cores screen shows the progress; launch the \
         game again afterwards."
    )
}

pub fn firmware_question(l: Lang, game: &str, files: &[String]) -> String {
    tr!(
        l,
        "« {} » demande des BIOS absents ou différents : {}. Le jeu peut ne pas démarrer.",
        "\"{}\" needs BIOS files that are missing or different: {}. The game may not start.",
        clean(game),
        clean_list(files)
    )
}

pub fn firmware_warning(l: Lang, files: &[String]) -> String {
    tr!(
        l,
        "BIOS facultatifs absents : {}",
        "Optional BIOS files missing: {}",
        clean_list(files)
    )
}

pub fn tampered(l: Lang, core: &str) -> String {
    let core = clean(core);
    tr!(
        l,
        "Le core « {core} » a été modifié depuis son installation : il n'est pas chargé. Le réinstaller ?",
        "The core \"{core}\" was modified after its installation: it is not loaded. Reinstall it?"
    )
}

pub fn game_failed(l: Lang, game: &str, e: &str) -> String {
    tr!(l, "« {} » : {}", "\"{}\": {}", clean(game), clean(e))
}

/// A launch that failed for a reason the user can act on: what happened + what to do.
pub fn launch_failed(l: Lang, game: &str, e: &str) -> String {
    format!("{} {}", game_failed(l, game, e), LAUNCH_FIX.get(l))
}

pub fn root_duplicate(l: Lang, path: &str) -> String {
    tr!(
        l,
        "{path} est déjà dans la liste.",
        "{path} is already in the list."
    )
}

/// The settings a switch wrote could not be read: the game would write the old ones over them.
pub fn launch_unread_config(l: Lang, game: &str, e: &str) -> String {
    tr!(
        l,
        "« {} » n'est pas lancé : les réglages (config.toml) n'ont pas pu être relus ({}). Vérifiez ce \
         fichier, puis réessayez.",
        "\"{}\" is not launched: the settings (config.toml) could not be read again ({}). Check this \
         file, then try again.",
        clean(game),
        clean(e)
    )
}

pub fn save_failed(l: Lang, e: &str) -> String {
    tr!(
        l,
        "Réglages non enregistrés : {e}",
        "Settings not saved: {e}"
    )
}

pub fn empty_hint(l: Lang, roms: &Path) -> String {
    let tab = TAB_GAMES.get(l);
    tr!(
        l,
        "Copiez vos ROMs dans {} (ou ajoutez un dossier dans Réglages › {tab}), puis lancez un scan.",
        "Copy your ROMs into {} (or add a folder in Settings › {tab}), then start a scan.",
        roms.display()
    )
}

pub fn covers_queued(l: Lang, n: usize) -> String {
    tr!(
        l,
        "Jaquettes : {n} à télécharger…",
        "Covers: {n} to download…"
    )
}

pub fn covers_summary(l: Lang, found: u32, missing: u32, source_broken: bool) -> String {
    const BROKEN: Tr = Tr::new(", source injoignable", ", source unreachable");
    let broken = if source_broken { BROKEN.get(l) } else { "" };
    tr!(
        l,
        "Jaquettes : {found} trouvées, {missing} introuvables{broken}",
        "Covers: {found} found, {missing} not found{broken}"
    )
}

pub(crate) fn dat_downloading(l: Lang, progress: &DatProgress) -> String {
    let (system, done, total) = (&progress.system, progress.done, progress.total);
    if progress.lists {
        return tr!(
            l,
            "Listes d'arcade : {} ({}/{total})…",
            "Arcade lists: {} ({}/{total})…",
            clean(system),
            done + 1
        );
    }
    tr!(
        l,
        "Base de jeux : {} ({}/{total})…",
        "Game database: {} ({}/{total})…",
        clean(system),
        done + 1
    )
}

pub fn dat_download_done(l: Lang, summary: &DatSummary) -> String {
    let mut parts = Vec::new();
    if !summary.lists_only {
        let (updated, unchanged) = (summary.updated.len(), summary.unchanged);
        parts.push(tr!(
            l,
            "Base de jeux : {updated} DAT mis à jour, {unchanged} inchangés",
            "Game database: DATs updated: {updated}, unchanged: {unchanged}"
        ));
    }
    if let Some(ListCount { updated, unchanged }) = summary.lists {
        parts.push(tr!(
            l,
            "Listes d'arcade : {updated} mises à jour, {unchanged} inchangées",
            "Arcade lists: updated: {updated}, unchanged: {unchanged}"
        ));
    }
    let mut s = parts.join(" · ");
    if !summary.failed.is_empty() {
        let names: Vec<String> = summary
            .failed
            .iter()
            .map(|(n, e)| format!("{} ({})", clean(n), clean(e.shown(l))))
            .collect();
        s.push_str(&tr!(l, " · échecs : {}", " · failed: {}", names.join(", ")));
    }
    if summary.offline {
        s.push_str(&tr!(
            l,
            " · réseau indisponible, téléchargement interrompu",
            " · no network, download interrupted"
        ));
    }
    s
}

/// Card and list title of a game (DAT names are untrusted).
pub fn game_title(title: &str) -> String {
    clean(title)
}

pub const BIOS_INSTALL_AND_LAUNCH: Tr = Tr::new("Installer et lancer", "Install and launch");
pub const DESKTOP_BUTTON: Tr = Tr::new("Bureau Atari ST", "Atari ST desktop");
pub const AMIGA_DESKTOP_BUTTON: Tr = Tr::same("Workbench / AROS");
pub const COMPUTERS_TITLE: Tr = Tr::new("Ordinateurs", "Computers");
pub const DEFAULT_INPUT_MODE: Tr = Tr::new("Mode par défaut :", "Default mode:");
pub const INPUT_MODE_AUTO: Tr = Tr::new(
    "Automatique (selon le système)",
    "Automatic (depends on the system)",
);
pub const INPUT_MODE_KEYBOARD: Tr = Tr::new("Clavier", "Keyboard");
pub const INPUT_MODE_JOYSTICK: Tr = Tr::same("Joystick");
pub const DEFAULT_INPUT_MODE_NOTE: Tr = Tr::new(
    "Automatique : joystick pour l'Amstrad CPC et le Commodore 64, clavier pour les autres. Le mode choisi en jeu \
     (touche hôte + J) est retenu pour ce jeu.",
    "Automatic: joystick for the Amstrad CPC and the Commodore 64, keyboard for the others. The mode chosen in a \
     game (host key + J) is remembered for that game.",
);
pub const AUTO_FAST_LOAD: Tr = Tr::new("Chargement accéléré automatique", "Automatic fast loading");
pub const AUTO_FAST_LOAD_NOTE: Tr = Tr::new(
    "Le core accélère l'émulation pendant les chargements de cassette ou de disquette (son coupé pendant ce temps).",
    "The core speeds up the emulation while a tape or a floppy disk is loading (no sound during that time).",
);
pub const CPC_BASIC_BUTTON: Tr = Tr::same("Amstrad CPC (BASIC)");
pub const C64_BASIC_BUTTON: Tr = Tr::same("Commodore 64 (BASIC)");
pub const OPEN_ROM_FOLDER: Tr = Tr::new("Dossier des ROMs", "ROM folder");

// ---- 3.0 : BIOS avant lancement, dossier des ROMs, fichiers non classés (design v3.0 §2) -------------------

pub const FALLBACK_CONTINUE: Tr = Tr::new(
    "Continuer avec la ROM intégrée",
    "Continue with the built-in ROM",
);
pub const USE_FALLBACK: Tr = Tr::new("Utiliser la ROM intégrée", "Use the built-in ROM");
pub const FALLBACK_NOTE: Tr = Tr::new(
    "Cet avertissement n'est affiché qu'une fois par jeu. Importer le fichier d'origine le copie \
         dans le dossier ci-dessus (vérifié par son empreinte).",
    "This warning is shown only once per game. Importing the original file copies it into the folder \
         above (checked by its hash).",
);

pub fn fallback_title(l: Lang, wanted: &str) -> String {
    if wanted.to_ascii_lowercase().starts_with("kick") {
        tr!(l, "Pas de Kickstart ({wanted})", "No Kickstart ({wanted})")
    } else {
        tr!(l, "BIOS absent ({wanted})", "BIOS missing ({wanted})")
    }
}

/// `others`: files of the same table present (a BIOS of another region, design v7.0 §2.1).
pub fn fallback_body(l: Lang, game: &str, label: &str, wanted: &str, others: &[String]) -> String {
    if !crate::ui::text::is_kickstart(wanted) {
        let others: Vec<String> = others.iter().map(|o| clean(o)).collect();
        return tr!(
            l,
            "« {} » : {}",
            "\"{}\": {}",
            clean(game),
            crate::ui::text::core_fallback_warning(l, &clean(label), &clean(wanted), &others)
        );
    }
    tr!(
        l,
        "« {} » attend {wanted}, absent du dossier des BIOS. Le jeu démarrera avec {} : la compatibilité \
         est limitée (beaucoup de jeux demandent le Kickstart d'origine).",
        "\"{}\" expects {wanted}, missing from the BIOS folder. The game will start with {}: \
         compatibility is limited (many games need the original Kickstart).",
        clean(game),
        clean(label)
    )
}

pub fn wrong_firmware_body(l: Lang, game: &str, wanted: &str) -> String {
    tr!(
        l,
        "« {} » attend {wanted} : le fichier présent ne correspond à aucune version connue. Le jeu peut \
         ne pas démarrer.",
        "\"{}\" expects {wanted}: the file present matches no known version. The game may not start.",
        clean(game)
    )
}

pub fn unreadable_firmware_body(l: Lang, wanted: &str, error: &str) -> String {
    tr!(
        l,
        "{wanted} est illisible : {}",
        "{wanted} is unreadable: {}",
        clean(error)
    )
}

pub fn game_options_failed(l: Lang, e: &str) -> String {
    tr!(
        l,
        "Options du jeu non enregistrées : {}",
        "Game options not saved: {}",
        clean(e)
    )
}

pub const FOLDER_OPENED: Tr = Tr::new(
    "Dossier ouvert dans le gestionnaire de fichiers.",
    "Folder opened in the file manager.",
);
pub const FOLDER_CHOOSE: Tr = Tr::new("Quel dossier ouvrir ?", "Which folder do you want to open?");
pub const FOLDER_TITLE: Tr = Tr::new("Dossier", "Folder");
pub const FOLDER_CONTAINER: Tr = Tr::new(
    "emu-rust tourne dans un conteneur Docker : le dossier ne peut pas s'ouvrir ici. Déposez vos \
         jeux dans ce dossier du conteneur (par exemple avec « docker cp »), ou montez un dossier de \
         votre ordinateur sur /data/roms (variable EMU_HOST_ROMS_DIR de compose.yaml), puis lancez « \
         Scanner ».",
    "emu-rust runs in a Docker container: the folder cannot be opened here. Put your games in this \
         folder of the container (for example with \"docker cp\"), or mount a folder of your computer on \
         /data/roms (EMU_HOST_ROMS_DIR variable of compose.yaml), then press \"Scan\".",
);
pub const FOLDER_NO_MANAGER: Tr = Tr::new(
    "Aucun gestionnaire de fichiers n'a pu ouvrir le dossier. Le voici :",
    "No file manager could open the folder. Here it is:",
);
pub const FOLDER_HOST_UNKNOWN: Tr = Tr::new(
    "Aucun dossier de l'hôte n'est monté (EMU_HOST_ROMS_DIR absent).",
    "No folder of the host is mounted (EMU_HOST_ROMS_DIR not set).",
);

pub fn folder_host(l: Lang, hint: &str) -> String {
    tr!(
        l,
        "Sur votre ordinateur, ce dossier est : {}",
        "On your computer, this folder is: {}",
        clean(hint)
    )
}

pub fn unclassified_title(l: Lang, n: usize) -> String {
    let s = plural(l, n as u64);
    tr!(
        l,
        "{n} fichier(s) non classé(s)",
        "{n} unclassified file{s}"
    )
}

pub const UNCLASSIFIED_HELP: Tr = Tr::new(
    "Ces fichiers ont une extension commune à plusieurs systèmes et ne figurent dans aucune base : \
         rangez chacun dans le dossier de son système, puis relancez « Scanner ».",
    "These files have an extension shared by several systems and are in no database: put each one in \
         the folder of its system, then press \"Scan\" again.",
);
pub const UNCLASSIFIED_SHOW: Tr =
    Tr::new("Voir les fichiers non classés", "Show unclassified files");

pub const SCAN_ERRORS_SHOW: Tr = Tr::new("Voir les fichiers non lus", "Show skipped files");
pub const SCAN_ERRORS_HELP: Tr = Tr::new(
    "Le scan n'a pas pu lire ces fichiers ou n'y a reconnu aucun jeu. Raison pour chacun :",
    "The scan could not read these files, or recognized no game in them. The reason for each one:",
);

pub fn scan_errors_title(l: Lang, n: usize) -> String {
    let s = plural(l, n as u64);
    tr!(l, "{n} fichier(s) non lu(s)", "{n} skipped file{s}")
}

pub fn scan_errors_more(l: Lang, n: usize) -> String {
    tr!(
        l,
        "… et {n} autre(s) : voir le Journal, filtre « Tout »",
        "… and {n} more: see the Log, \"All\" filter"
    )
}

const ANY_FOLDER: Tr = Tr::new("roms/<système>/", "roms/<system>/");
/// Between two choices.
const OR: Tr = Tr::new(" ou ", " or ");

/// One unclassified file and the folders it may go to (`roms/<id>/` of every system accepting its extension).
pub fn unclassified_line(l: Lang, path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    // Never the arcade machine: most `.zip` files are not arcade games.
    let ids: Vec<String> = emu_library::systems_for_extension(&ext)
        .iter()
        .map(|s| format!("roms/{}/", s.id))
        .collect();
    let advice = if ids.is_empty() {
        let any = ANY_FOLDER.get(l);
        // Neither its folder nor its first track said which console: cartridges and floppies tell by their extension.
        if emu_library::ARCHIVE_EXTENSIONS.contains(&ext.as_str()) {
            tr!(
                l,
                "{any} (un CD : roms/megacd/, roms/psx/ ou roms/3do/)",
                "{any} (a CD: roms/megacd/, roms/psx/ or roms/3do/)"
            )
        } else {
            any.to_owned()
        }
    } else {
        ids.join(OR.get(l))
    };
    tr!(
        l,
        "{} : rangez ce fichier dans {advice}",
        "{}: put this file in {advice}",
        path.display()
    )
}

/// Title of a launch without content: « Bureau Atari ST », « Amstrad CPC (BASIC) » for the 8-bit computers.
pub fn desktop_title(l: Lang, system_id: &str, system: &str) -> String {
    match system_id {
        "cpc" | "c64" => format!("{system} (BASIC)"),
        _ => tr!(l, "Bureau {system}", "{system} desktop"),
    }
}

pub fn desktop_needs_core(l: Lang, core: &str) -> String {
    tr!(
        l,
        "Le core {core} n'est pas installé : l'installer depuis l'écran « Cores ».",
        "The core {core} is not installed: install it from the \"Cores\" screen."
    )
}

// ---- BIOS manquant, générique (design v6.0 §2.1 ; repris du dialogue Mega CD de la 2.1) ----------------

pub const FIRMWARE_RETRY: Tr = Tr::new("Réessayer", "Retry");
pub const COPY_PATH: Tr = Tr::new("Copier le chemin", "Copy the path");
pub const PATH_COPIED: Tr = Tr::new(
    "Chemin copié dans le presse-papiers.",
    "Path copied to the clipboard.",
);
pub const FIRMWARE_NO_DOWNLOAD: Tr = Tr::new(
    "emu-rust ne télécharge jamais de BIOS commercial.",
    "emu-rust never downloads commercial BIOS files.",
);
pub const FIRMWARE_STILL_MISSING: Tr = Tr::new(
    "Rien de nouveau : vérifiez le nom exact et le dossier.",
    "Nothing new: check the exact name and the folder.",
);

const JAPAN: Tr = Tr::new("Japon", "Japan");

/// Region of a game, as in « un jeu Europe ».
pub fn region_name(l: Lang, region: emu_library::DiscRegion) -> &'static str {
    match region {
        emu_library::DiscRegion::Europe => "Europe",
        emu_library::DiscRegion::Usa => "USA",
        emu_library::DiscRegion::Japan => JAPAN.get(l),
    }
}

/// Order of the region keys of a table in the messages (Europe, USA, Japon, then the rest).
pub fn region_order(key: &str) -> usize {
    ["europe", "usa", "japan"]
        .iter()
        .position(|k| *k == key)
        .unwrap_or(usize::MAX)
}

/// « bios_CD_E.bin (Europe) ».
pub fn file_with_region(file: &str, region: Option<&str>) -> String {
    match region {
        Some(r) => format!("{} ({r})", clean(file)),
        None => clean(file),
    }
}

/// `BIOS manquant : bios_CD_E.bin (Mega CD / Sega CD, Europe)`; `any_of`: the region is unknown, any file of the
/// table will do (no single name in the title).
pub fn firmware_missing_title(
    l: Lang,
    wanted: &str,
    system: Option<&str>,
    region: Option<&str>,
    any_of: bool,
) -> String {
    let wanted = clean(wanted);
    match (any_of, system, region) {
        (true, Some(system), _) => tr!(l, "BIOS manquant ({})", "Missing BIOS ({})", clean(system)),
        (true, None, _) => tr!(l, "BIOS manquant", "Missing BIOS"),
        (false, Some(system), Some(region)) => {
            tr!(
                l,
                "BIOS manquant : {wanted} ({}, {region})",
                "Missing BIOS: {wanted} ({}, {region})",
                clean(system)
            )
        }
        (false, Some(system), None) => tr!(
            l,
            "BIOS manquant : {wanted} ({})",
            "Missing BIOS: {wanted} ({})",
            clean(system)
        ),
        (false, None, Some(region)) => tr!(
            l,
            "BIOS manquant : {wanted} ({region})",
            "Missing BIOS: {wanted} ({region})"
        ),
        (false, None, None) => tr!(l, "BIOS manquant : {wanted}", "Missing BIOS: {wanted}"),
    }
}

const IS_PRESENT: Tr = Tr::new("est présent", "is present");
const ARE_PRESENT: Tr = Tr::new("sont présents", "are present");

/// Dialog body: the exact name (or every name of the table when the region is unknown), the other files present.
pub fn firmware_missing_body(
    l: Lang,
    game: &str,
    region: Option<&str>,
    wanted: &str,
    alternatives: &[String],
    others_present: &[String],
) -> String {
    let game = clean(game);
    let wanted = clean(wanted);
    let then = tr!(
        l,
        "puis choisissez « {} » (ou « {} » pour le choisir et le vérifier).",
        "then choose \"{}\" (or \"{}\" to choose and check it).",
        FIRMWARE_RETRY.get(l),
        crate::cores_ui::text::IMPORT_BUTTON.get(l)
    );
    let mut s = if !alternatives.is_empty() {
        tr!(
            l,
            "La région de « {game} » n'a pas pu être lue. Copiez votre BIOS dans le dossier ci-dessous, sous \
         l'un des noms exacts {} (majuscules et minuscules comprises), {then}",
            "The region of \"{game}\" could not be read. Copy your BIOS into the folder below, under one of \
         the exact names {} (including uppercase and lowercase), {then}",
            or_list(l, alternatives)
        )
    } else if let Some(region) = region {
        tr!(
            l,
            "« {game} » est un jeu {region}. Copiez votre BIOS dans le dossier ci-dessous, sous le nom exact \
         {wanted} (majuscules et minuscules comprises), {then}",
            "The region of \"{game}\" is {region}. Copy your BIOS into the folder below, under the exact \
         name {wanted} (including uppercase and lowercase), {then}"
        )
    } else {
        tr!(
            l,
            "« {game} » a besoin du fichier {wanted}. Copiez-le dans le dossier ci-dessous, sous ce nom \
         exact (majuscules et minuscules comprises), {then}",
            "\"{game}\" needs the file {wanted}. Copy it into the folder below, under this exact name \
         (including uppercase and lowercase), {then}"
        )
    };
    if let (Some(region), false) = (region, others_present.is_empty()) {
        let verb = if others_present.len() == 1 {
            IS_PRESENT.get(l)
        } else {
            ARE_PRESENT.get(l)
        };
        let others: Vec<String> = others_present.iter().map(|o| clean(o)).collect();
        s.push_str(&tr!(
            l,
            "\n{} {verb}, mais ce jeu est {region}.",
            "\n{} {verb}, but the region of this game is {region}.",
            others.join(", ")
        ));
    }
    s
}

/// « a, b ou c ».
fn or_list(l: Lang, items: &[String]) -> String {
    match items.split_last() {
        Some((last, rest)) if !rest.is_empty() => {
            tr!(l, "{} ou {last}", "{} or {last}", rest.join(", "))
        }
        _ => items.join(""),
    }
}

/// The system folder, shown selectable (absolute path, local only).
pub fn system_dir_text(dir: &Path) -> String {
    clean(&dir.display().to_string())
}

pub const PAD_TITLE: Tr = Tr::new("Manette", "Controller");
pub const PAD_ENABLED: Tr = Tr::new("Activer les manettes", "Turn on controllers");
pub const PAD_DISABLED_NOTE: Tr = Tr::new("Manettes désactivées.", "Controllers turned off.");
pub const PAD_UNAVAILABLE: Tr = Tr::new(
    "Manettes indisponibles (option --no-gamepad, compilation sans manette ou service système absent).",
    "Controllers not available (--no-gamepad option, build without controller support, or missing system service).",
);
pub const PAD_NONE: Tr = Tr::new("Aucune manette branchée.", "No controller connected.");
pub const PAD_DEADZONE: Tr = Tr::new("Zone morte du stick", "Stick dead zone");
pub const PAD_TRIGGER: Tr = Tr::new(
    "Seuil des gâchettes (L2 / R2)",
    "Trigger threshold (L2 / R2)",
);
pub const PAD_HOTKEY: Tr = Tr::new("Bouton des raccourcis :", "Shortcut button:");
pub const PAD_HOTKEY_MODE: Tr = Tr::same("PS");
pub const PAD_HOTKEY_SELECT: Tr = Tr::same("Share / Select");
pub const PAD_PAUSE_ON_DISCONNECT: Tr = Tr::new(
    "Mettre le jeu en pause si la manette est débranchée",
    "Pause the game if the controller is disconnected",
);
pub const PAD_REMAP_TITLE: Tr = Tr::new("Remappage des boutons", "Button remapping");
pub const PAD_PS_MODE: Tr = Tr::new(
    "Manette PlayStation par défaut :",
    "Default PlayStation controller:",
);
pub const PAD_PS_DIGITAL: Tr = Tr::new("Numérique", "Digital");
pub const PAD_PS_DUALSHOCK: Tr = Tr::new("DualShock (analogique)", "DualShock (analog)");
pub const PAD_PS_MODE_NOTE: Tr = Tr::new(
    "Numérique : le stick gauche fait la croix (jeux d'origine). DualShock : sticks analogiques, L3 / R3. Chaque \
     jeu peut changer depuis son menu (« Manette »).",
    "Digital: the left stick acts as the D-pad (original games). DualShock: analog sticks, L3 / R3. Each game can \
     change this from its menu (\"Controller\").",
);
pub const PAD_REMAP_NOTE: Tr = Tr::new(
    "Choisir un bouton du jeu, puis appuyer sur le bouton de la manette à lui associer (Échap : annuler). Pris en \
     compte au prochain lancement d'un jeu.",
    "Choose a button of the game, then press the controller button to assign to it (Esc: cancel). Used the next \
     time a game is launched.",
);
pub const PAD_REMAP_SYSTEM: Tr = Tr::new("Système :", "System:");
pub const PAD_REMAP_CHANGE: Tr = Tr::new("Changer", "Change");
pub const PAD_REMAP_CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const PAD_REMAP_RESET: Tr = Tr::new(
    "Rétablir les boutons par défaut de ce système",
    "Restore the default buttons of this system",
);
pub const PAD_REMAP_WAIT: Tr = Tr::new(
    "Appuyez sur un bouton de la manette…",
    "Press a button on the controller…",
);
pub const PAD_REMAP_NONE: Tr = Tr::same("—");
pub const PAD_REMAP_NO_PAD: Tr = Tr::new(
    "Branchez une manette pour changer un bouton.",
    "Connect a controller to change a button.",
);
pub const PAD_REMAP_MODE: Tr = Tr::new(
    "Le bouton PS sert aux raccourcis : choisissez-en un autre.",
    "The PS button is used for shortcuts: choose another one.",
);

pub const LEARN_TITLE: Tr = Tr::new("Configurer une manette", "Set up a controller");
pub const LEARN_NOTE: Tr = Tr::new(
    "Pour une manette non reconnue ou mal configurée : on vous demande un bouton à la fois.",
    "For a controller that is not recognized, or is set up incorrectly: you are asked for one button at a time.",
);
pub const LEARN_CONFIGURE: Tr = Tr::new("Configurer", "Set up");
pub const LEARN_FORGET: Tr = Tr::new("Oublier", "Forget");
pub const LEARN_LEARNED: Tr = Tr::new("apprise", "learned");
pub const LEARN_SHAPE: Tr = Tr::new("Forme de la manette :", "Shape of the controller:");
pub const LEARN_START: Tr = Tr::new("Commencer", "Start");
pub const LEARN_SKIP: Tr = Tr::new("Passer", "Skip");
pub const LEARN_BACK: Tr = Tr::new("Revenir", "Back");
pub const LEARN_CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const LEARN_SAVE: Tr = Tr::new("Enregistrer", "Save");
pub const LEARN_DONE: Tr = Tr::new(
    "Terminé. Vérifiez la liste, puis enregistrez.",
    "Done. Check the list, then save.",
);
pub const LEARN_NOT_SET: Tr = Tr::new("non défini", "not set");
pub const LEARN_EMPTY: Tr = Tr::new(
    "Aucun bouton appris : rien à enregistrer.",
    "No button learned: nothing to save.",
);
pub const LEARN_DISCONNECTED: Tr = Tr::new(
    "Manette débranchée : configuration annulée.",
    "Controller disconnected: setup canceled.",
);
pub const LEARN_SAVED: Tr = Tr::new("Manette enregistrée.", "Controller saved.");
pub const LEARN_FORGOTTEN: Tr = Tr::new(
    "Configuration de la manette oubliée.",
    "Controller setup forgotten.",
);

pub fn learn_layout_label(layout: crate::gamepad::PadLayout) -> Tr {
    use crate::gamepad::PadLayout as L;
    match layout {
        L::Snes => Tr::same("Super Nintendo"),
        L::Nes => Tr::same("NES"),
        L::MegaDrive3 => Tr::new("Mega Drive (3 boutons)", "Mega Drive (3 buttons)"),
        L::MegaDrive6 => Tr::new("Mega Drive (6 boutons)", "Mega Drive (6 buttons)"),
    }
}

pub fn learn_prompt(l: Lang, label: &str) -> String {
    tr!(l, "Appuyez sur : {label}", "Press: {label}")
}

pub fn learn_progress(l: Lang, done: usize, total: usize) -> String {
    tr!(
        l,
        "Étape {} sur {total}",
        "Step {} of {total}",
        (done + 1).min(total)
    )
}

pub fn learn_used(l: Lang, label: &str) -> String {
    tr!(
        l,
        "Cette entrée est déjà utilisée pour « {label} ». Choisissez-en une autre.",
        "This input is already used for \"{label}\". Choose another one."
    )
}

pub const PAD_NOTICE_DISMISS: Tr = Tr::new("Ignorer", "Ignore");

pub fn pad_unrecognized(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Manette non reconnue : {}",
        "Controller not recognized: {}",
        clean(name)
    )
}

pub fn learn_title_for(l: Lang, name: &str) -> String {
    tr!(l, "Manette : {}", "Controller: {}", clean(name))
}

pub fn pad_name(name: &str) -> String {
    clean(name)
}

pub fn pad_line(l: Lang, port: usize, name: &str) -> String {
    tr!(l, "Port {} : {}", "Port {}: {}", port + 1, clean(name))
}

pub fn pad_button_label(button: crate::gamepad::PadButton) -> Tr {
    use crate::gamepad::PadButton as P;
    match button {
        P::South => Tr::new("Croix", "Cross"),
        P::East => Tr::new("Rond", "Circle"),
        P::West => Tr::new("Carré", "Square"),
        P::North => Tr::same("Triangle"),
        P::L1 => Tr::same("L1"),
        P::R1 => Tr::same("R1"),
        P::L2 => Tr::same("L2"),
        P::R2 => Tr::same("R2"),
        P::Select => Tr::same("Share"),
        P::Start => Tr::same("Options"),
        P::Mode => Tr::same("PS"),
        P::L3 => Tr::same("L3"),
        P::R3 => Tr::same("R3"),
        P::DPadUp => Tr::new("Croix directionnelle haut", "D-pad up"),
        P::DPadDown => Tr::new("Croix directionnelle bas", "D-pad down"),
        P::DPadLeft => Tr::new("Croix directionnelle gauche", "D-pad left"),
        P::DPadRight => Tr::new("Croix directionnelle droite", "D-pad right"),
    }
}

// ---- Extraction before a launch (design v8.1 §3.1) ------------------------------------------------------

pub const PREPARE_TITLE: Tr = Tr::new("Préparation du jeu…", "Preparing the game…");
pub const PREPARE_READING: Tr = Tr::new("Lecture de l'archive…", "Reading the archive…");
pub const PREPARE_WAITS_SCAN: Tr = Tr::new(
    "Un scan est en cours : l'extraction commence dès qu'il laisse la place.",
    "A scan is running: the extraction will start as soon as the scan allows it.",
);
pub const PREPARE_CANCELLING: Tr = Tr::new("Annulation en cours…", "Canceling…");
pub const PREPARE_NOTE: Tr = Tr::new(
    "L'archive n'est jamais modifiée ; les sauvegardes sont gardées comme pour un .zip.",
    "The archive is never modified; saves are kept as for a .zip.",
);
pub const PREPARE_CANCELLED: Tr =
    Tr::new("Préparation du jeu annulée.", "Game preparation canceled.");
pub const PREPARE_BUSY: Tr = Tr::new(
    "Un jeu est déjà en préparation.",
    "A game is already being prepared.",
);
pub const PREPARE_DURING_TIDY: Tr = Tr::new(
    "tâche en cours : les ROMs sont en train d'être rangées. Relancez ce jeu à la fin du rangement.",
    "task in progress: the ROMs are being organized. Launch this game again when it is over.",
);
pub const PREPARE_STOPPED: Tr = Tr::new(
    "la préparation s'est arrêtée sans résultat (voir le Journal).",
    "the preparation stopped without a result (see the Log).",
);

/// Confirmation of a working copy that cannot be locked (design v8.1 §3.2).
pub const UNPROTECTED_TITLE: Tr = Tr::new(
    "Copie de travail non protégée",
    "Working copy not protected",
);
pub const UNPROTECTED_ANYWAY: Tr = Tr::new("Jouer quand même", "Play anyway");
pub const UNPROTECTED_NO_STATES: Tr = Tr::new(
    "Les sauvegardes d'état ne seront pas disponibles pendant cette partie.",
    "Save states will not be available during this game.",
);
pub const UNPROTECTED_SAVED_KEPT: Tr = Tr::new(
    "Les disquettes déjà enregistrées sont gardées, mais cette partie ne les utilisera pas.",
    "The floppy disks already saved are kept, but this game will not use them.",
);

pub fn unprotected_body(l: Lang, game: &str) -> String {
    tr!(
        l,
        "emu-rust ne peut pas protéger la copie de travail de « {} ». Vous pouvez jouer quand même, mais \
         ce que le jeu écrira sur ses disquettes sera perdu en quittant.",
        "emu-rust cannot protect the working copy of \"{}\". You can play anyway, but what the game \
         writes to its floppy disks will be lost when you quit.",
        clean(game)
    )
}

/// A DOS game in a `.7z`: converted once, then reused.
pub fn prepare_dos_body(l: Lang, game: &str) -> String {
    tr!(
        l,
        "Préparation de « {} » : l'archive est convertie au premier lancement, puis réutilisée.",
        "Preparing \"{}\": the archive is converted at the first launch, then reused.",
        clean(game)
    )
}

pub fn prepare_body(l: Lang, game: &str) -> String {
    tr!(
        l,
        "Extraction de « {} » avant le lancement.",
        "Extracting \"{}\" before the launch.",
        clean(game)
    )
}

/// Above [`PREPARE_READING`]: the CD may be in the cache already, nothing is extracted yet.
pub fn finding_body(l: Lang, game: &str) -> String {
    tr!(l, "Jeu : « {} ».", "Game: \"{}\".", clean(game))
}

/// The question before the CD of an archive is extracted (design v8.1 §9.3.10).
pub const DISC_TITLE: Tr = Tr::new("CD dans une archive", "CD in an archive");
pub const DISC_EXTRACT: Tr = Tr::new("Extraire", "Extract");
pub const DISC_NOTE: Tr = Tr::new(
    "L'archive n'est jamais modifiée.",
    "The archive is never modified.",
);
pub const DISC_CANCELLED: Tr = Tr::new(
    "Extraction annulée. Vous pouvez aussi décompresser l'archive vous-même, puis relancer un scan.",
    "Extraction canceled. You can also extract the archive yourself, then scan again.",
);

pub fn disc_question(l: Lang, game: &str, bytes: u64) -> String {
    tr!(
        l,
        "« {} » est un CD dans une archive. Pour y jouer, emu-rust l'extrait dans son cache ({}). La \
         première fois peut être longue ; ensuite, le CD est réutilisé.",
        "\"{}\" is a CD in an archive. To play it, emu-rust extracts it into its cache ({}). The first \
         time may take a while; after that, the CD is reused.",
        clean(game),
        megabytes(l, bytes)
    )
}

pub fn disc_will_be_over_limit(l: Lang, total: u64, limit: u64) -> String {
    tr!(
        l,
        "Le cache dépassera sa limite de {} ({} en tout) : les autres copies sont à garder.",
        "The cache will exceed its limit of {} ({} in total): the other copies have to be kept.",
        megabytes(l, limit),
        megabytes(l, total)
    )
}

/// The same, once the CD is extracted.
pub fn disc_over_limit(l: Lang, total: u64, limit: u64) -> String {
    let tab = TAB_STORAGE.get(l);
    tr!(
        l,
        "Le cache dépasse sa limite de {} ({} en tout) : les autres copies sont à garder. Vous pouvez \
         l'augmenter dans les Réglages › {tab}.",
        "The cache exceeds its limit of {} ({} in total): the other copies have to be kept. You can \
         increase it in Settings › {tab}.",
        megabytes(l, limit),
        megabytes(l, total)
    )
}

// ---- Extracted CDs, in the settings (design v8.1 §9.3.10) --------------------------------------------------------

pub const DISCS_MEASURING: Tr = Tr::new("CD extraits : calcul…", "Extracted CDs: calculating…");
pub const DISCS_CLEAR: Tr = Tr::new("Supprimer les CD extraits", "Delete extracted CDs");
pub const DISCS_CLEAR_YES: Tr = Tr::new("Supprimer", "Delete");
pub const DISCS_CLEARING: Tr = Tr::new(
    "Suppression des CD extraits…",
    "Deleting the extracted CDs…",
);
pub const DISCS_NONE: Tr = Tr::new(
    "Aucun CD extrait à supprimer.",
    "No extracted CD to delete.",
);
pub const DISCS_CLEAR_STOPPED: Tr = Tr::new(
    "La suppression des CD extraits s'est arrêtée sans résultat (voir le Journal).",
    "The deletion of the extracted CDs stopped without a result (see the Log).",
);

pub fn discs_extracted(l: Lang, discs: u32, bytes: u64) -> String {
    tr!(
        l,
        "CD extraits : {discs} ({})",
        "Extracted CDs: {discs} ({})",
        disc_space(l, bytes)
    )
}

pub fn discs_clear_question(l: Lang, discs: u32, bytes: u64) -> String {
    let what = match discs {
        0 => tr!(
            l,
            "les restes d'extraction",
            "the leftover extraction files"
        ),
        1 => tr!(l, "1 CD extrait", "1 extracted CD"),
        n => tr!(l, "{n} CD extraits", "{n} extracted CDs"),
    };
    tr!(
        l,
        "Supprimer {what} et libérer jusqu'à {} ? Vos archives et vos sauvegardes ne sont pas touchées ; \
         un CD supprimé est extrait de nouveau quand vous y rejouez.",
        "Delete {what} and free up to {}? Your archives and your saves are not touched; a deleted CD is \
         extracted again when you play it again.",
        disc_space(l, bytes)
    )
}

const DISC_IN_USE: Tr = Tr::new(
    "partie en cours ou CD occupé",
    "game in progress or CD in use",
);
const DISC_KEPT: Tr = Tr::new(
    "le dossier contient un fichier que vous avez ajouté",
    "the folder contains a file that you added",
);

/// `in_use`: busy, here or elsewhere. `kept`: the user added a file to their folder.
pub fn discs_cleared(l: Lang, removed: u32, freed: u64, in_use: u32, kept: u32) -> String {
    let mut done = match (removed, freed) {
        (0, 0) => tr!(l, "Aucun CD supprimé.", "No CD deleted."),
        (0, _) => tr!(l, "{} libérés.", "{} freed.", disc_space(l, freed)),
        (1, _) => tr!(
            l,
            "1 CD supprimé, {} libérés.",
            "1 CD deleted, {} freed.",
            disc_space(l, freed)
        ),
        (n, _) => tr!(
            l,
            "{n} CD supprimés, {} libérés.",
            "{n} CDs deleted, {} freed.",
            disc_space(l, freed)
        ),
    };
    for (discs, why) in [(in_use, DISC_IN_USE), (kept, DISC_KEPT)] {
        if discs > 0 {
            let s = plural(l, discs.into());
            let why = why.get(l);
            done.push_str(&tr!(
                l,
                " {discs} CD gardé{s} : {why}.",
                " {discs} CD{s} kept: {why}."
            ));
        }
    }
    done
}

pub fn discs_clear_failed(l: Lang, e: &str) -> String {
    tr!(
        l,
        "Les CD extraits n'ont pas tous été supprimés : {}",
        "Some extracted CDs were not deleted: {}",
        clean(e)
    )
}

/// In the unit of the setting of the cache, or thousands of it: « 1,4 Go ».
fn disc_space(l: Lang, bytes: u64) -> String {
    const GB: u64 = 1_000_000_000;
    if bytes < GB {
        return megabytes(l, bytes);
    }
    let tenths = bytes / (GB / 10);
    tr!(l, "{},{} Go", "{}.{} GB", tenths / 10, tenths % 10)
}

/// Rounded up, in the unit of the setting of the cache.
fn megabytes(l: Lang, bytes: u64) -> String {
    archive_cache_size(l, bytes.div_ceil(1_000_000))
}

// ---- PC-DOS (design v4.0) ---------------------------------------------------------------------------------

pub const DOS_FOLDER_HINT: Tr = Tr::new(
    "P : lancer un autre programme de ce jeu",
    "P: launch another program of this game",
);
pub const DOS_SNAPSHOT_TITLE: Tr = Tr::new("Préparation du jeu…", "Preparing the game…");
pub const DOS_SNAPSHOT_NOTE: Tr = Tr::new(
    "Une copie du dossier est rangée dans le cache (vos fichiers ne sont jamais modifiés) ; elle est \
         refaite seulement si le dossier change.",
    "A copy of the folder is kept in the cache (your files are never modified); it is made again \
         only if the folder changes.",
);
pub const DOS_SNAPSHOT_CANCELLED: Tr =
    Tr::new("Préparation du jeu annulée.", "Game preparation canceled.");
pub const DOS_BUSY: Tr = Tr::new(
    "Un jeu DOS est déjà en préparation.",
    "A DOS game is already being prepared.",
);
pub const DOS_NO_PROGRAM: Tr = Tr::new(
    "Aucun programme (.exe, .com, .bat) à la racine de ce dossier.",
    "No program (.exe, .com, .bat) at the root of this folder.",
);
pub const DOS_PROGRAMS_TITLE: Tr = Tr::new("Lancer un autre programme…", "Launch another program…");
pub const DOS_PROGRAMS_HINT: Tr = Tr::new(
    "Flèches / Tab : choisir · Entrée : valider · Échap : retour. Les programmes des sous-dossiers \
         et des images se lancent depuis le menu DOS.",
    "Arrow keys / Tab: choose · Enter: select · Esc: back. Programs in subfolders and images are \
         launched from the DOS menu.",
);
pub const DOS_ONCE: Tr = Tr::new("Pour cette fois", "Just this once");
pub const DOS_BY_DEFAULT: Tr = Tr::new(
    "Par défaut (à chaque lancement)",
    "By default (at each launch)",
);
pub const DOS_AUTOBOOT_WINS: Tr = Tr::new(
    "Un programme a été choisi dans le menu DOS (touche Droite) : il reste lancé par défaut. \
         Utilisez « Changer de programme de démarrage » dans le menu du jeu.",
    "A program was chosen in the DOS menu (Right key): it is still launched by default. Use \"Change \
         the startup program\" in the menu of the game.",
);
pub const DOS_CLEAR_DEFAULT: Tr = Tr::new("Revenir au menu DOS", "Go back to the DOS menu");
pub const DOS_DEFAULT_CLEARED: Tr = Tr::new(
    "Programme par défaut retiré : le menu DOS choisira.",
    "Default program removed: the DOS menu will choose.",
);
pub const ARCHIVE_CACHE_SECTION: Tr = Tr::same("Archives");
pub const ARCHIVE_CACHE_LABEL: Tr = Tr::new(
    "Cache d'extraction (place maximale des copies de disquettes et des jeux DOS tirés d'un .7z, et des CD \
     extraits) :",
    "Extraction cache (maximum space for the copies of floppy disks and DOS games taken from a .7z, and for \
     extracted CDs):",
);
pub fn archive_cache_note(l: Lang, min_mb: u64) -> String {
    tr!(
        l,
        "Au-delà, des copies sont supprimées, les moins récemment utilisées d'abord, puis refaites au besoin : les CD \
         extraits, sauf pendant leur partie ou si leur dossier contient un fichier ajouté à la main, et les copies non \
         modifiées tirées d'un .7z. Les copies qui portent une progression ne sont jamais supprimées. Minimum : {}.",
        "Beyond that, copies are deleted, the least recently used first, then made again when needed: extracted CDs, \
         except while their game is running or if you added a file to their folder, and unchanged copies taken from a \
         .7z. Copies that hold your progress are never deleted. Minimum: {}.",
        archive_cache_size(l, min_mb)
    )
}

pub fn archive_cache_size(l: Lang, mb: u64) -> String {
    tr!(l, "{mb} Mo", "{mb} MB")
}

pub const DOS_CACHE_SECTION: Tr = Tr::new("Jeux DOS", "DOS games");
pub const DOS_CACHE_NOTE: Tr = Tr::new(
    "Copies des jeux en dossier et des jeux tirés d'un .7z : supprimées, puis refaites au besoin. \
         Vos sauvegardes ne sont pas touchées.",
    "Copies of folder games and of games taken from a .7z: deleted, then made again when needed. \
         Your saves are not touched.",
);
pub const DOS_CACHE_CLEARED: Tr = Tr::new("Cache DOS vidé.", "DOS cache cleared.");

pub fn dos_snapshot_body(l: Lang, game: &str) -> String {
    tr!(
        l,
        "Copie de « {game} » dans le cache avant le premier lancement.",
        "Copying \"{game}\" into the cache before the first launch."
    )
}

pub fn dos_default_program(l: Lang, program: &str) -> String {
    tr!(
        l,
        "Programme par défaut : {program}",
        "Default program: {program}"
    )
}

pub fn dos_cache_button(l: Lang, size: Option<u64>) -> String {
    match size {
        Some(s) => tr!(
            l,
            "Vider le cache DOS ({})",
            "Clear DOS cache ({})",
            crate::ui::text::format_size(l, s)
        ),
        None => tr!(
            l,
            "Vider le cache DOS (calcul…)",
            "Clear DOS cache (calculating…)"
        ),
    }
}

/// `in_use`: copies kept because another window plays their game.
pub fn dos_cache_cleared(l: Lang, in_use: u64) -> String {
    let cleared = DOS_CACHE_CLEARED.get(l);
    match in_use {
        0 => cleared.to_owned(),
        1 => tr!(
            l,
            "{cleared} 1 copie gardée : utilisée par une autre fenêtre.",
            "{cleared} 1 copy kept: used by another window."
        ),
        n => tr!(
            l,
            "{cleared} {n} copies gardées : utilisées par une autre fenêtre.",
            "{cleared} {n} copies kept: used by another window."
        ),
    }
}

pub fn dos_cache_failed(l: Lang, e: &str) -> String {
    tr!(l, "Cache DOS non vidé : {e}", "DOS cache not cleared: {e}")
}

pub const APP_TITLE: Tr = Tr::same("Application");
pub const SHOW_TERMINAL: Tr = Tr::new(
    "Afficher le terminal (après redémarrage)",
    "Show the terminal (after restart)",
);
pub const JOURNAL_LINK: Tr = Tr::new("Ouvrir le journal", "Open the log");

pub const HELP_MARK: Tr = Tr::same("?");
pub const HELP_HINT: Tr = Tr::new(
    "Ouvrir l'aide de cette section",
    "Open the help for this section",
);

// ---- Sega CD 32X manual mark (ADR 0024 §2, §4, design v7.5 §3) ----------------------------------------------------

pub const CD32X_TITLE: Tr = Tr::new("CD 32X", "32X CD");
pub const CD32X_MENU_ON: Tr = Tr::new("Ce jeu est un CD 32X", "This game is a 32X CD");
pub const CD32X_MENU_OFF: Tr = Tr::new("Ce n'est pas un CD 32X", "This is not a 32X CD");
/// Help line when the selected game may be a CD 32X (unknown content, e.g. every `.chd`).
pub const CD32X_INVITE: Tr = Tr::new(
    "Jeu Sega CD 32X ? Clic droit > Ce jeu est un CD 32X (ou touche X)",
    "Sega CD 32X game? Right-click > This game is a 32X CD (or X key)",
);
/// Help line of a game that can be marked by hand.
pub const CD32X_KEY_ON: Tr = Tr::new("X : ce jeu est un CD 32X", "X: this game is a 32X CD");
/// Help line of a game marked by hand.
pub const CD32X_KEY_OFF: Tr = Tr::new("X : ce n'est pas un CD 32X", "X: this is not a 32X CD");

pub fn cd32x_save_failed(l: Lang, game: &str, e: &str) -> String {
    tr!(
        l,
        "Marque CD 32X de « {} » annulée, réglages non enregistrés : {}",
        "32X CD mark of \"{}\" undone, settings not saved: {}",
        clean(game),
        clean(e)
    )
}

pub const CD32X_FILE_CHANGED: Tr = Tr::new(
    "son fichier a changé depuis le dernier scan.",
    "its file has changed since the last scan.",
);

/// The mark read on the disc itself; the game is launched with picodrive all the same.
pub fn cd32x_not_stored(l: Lang, game: &str, e: &str) -> String {
    tr!(
        l,
        "Marque CD 32X de « {} » non enregistrée : {}",
        "32X CD mark of \"{}\" not saved: {}",
        clean(game),
        clean(e)
    )
}

const CD32X_OTHER_DISCS: Tr = Tr::new(
    " Si le jeu a d'autres disques listés à part, marquez-les aussi.",
    " If the game has other discs listed separately, mark them too.",
);

/// After marking: the core change, the saves not carried over, same-name games, other discs (ADR 0024 §2, §4).
pub fn cd32x_marked(l: Lang, game: &str, same_name: usize) -> String {
    let mut msg = tr!(
        l,
        "« {} » sera lancé avec le core picodrive, et non plus avec celui du Mega CD. Ses sauvegardes \
         faites avec genesis_plus_gx (.brm) ne sont pas reprises.",
        "\"{}\" will be launched with the picodrive core instead of the usual Mega CD core. Its \
         saves made with genesis_plus_gx (.brm) are not carried over.",
        clean(game)
    );
    if same_name > 1 {
        msg.push_str(&tr!(l,
" {same_name} jeux Mega CD portent ce nom de fichier : tous seront lancés avec picodrive.",
" {same_name} Mega CD games have this file name: all of them will be launched with picodrive."

        ));
    }
    msg.push_str(CD32X_OTHER_DISCS.get(l));
    msg
}

pub fn cd32x_unmarked(l: Lang, game: &str, same_name: usize) -> String {
    let mut msg = tr!(
        l,
        "« {} » n'est plus marqué CD 32X : il sera lancé avec le core habituel du Mega CD.",
        "\"{}\" is no longer marked as a 32X CD: it will be launched with the usual Mega CD core.",
        clean(game)
    );
    if same_name > 1 {
        msg.push_str(&tr!(
            l,
            " {same_name} jeux Mega CD portent ce nom de fichier : tous perdent la marque.",
            " {same_name} Mega CD games have this file name: all of them lose the mark."
        ));
    }
    msg
}

// ---- Systèmes non testés : lancement (ADR 0025 §5, §6, §7) ------------------------------------------------

pub const CUSTOM_ACCEPT_TITLE: Tr = Tr::new("Contenu non vérifié", "Unverified content");
pub const CUSTOM_ACCEPT_YES: Tr = Tr::new("Accepter et continuer", "Accept and continue");
pub const CUSTOM_UNTESTED_TITLE: Tr = Tr::new("Système non testé", "Untested custom system");
pub const CUSTOM_TRY_AND_LAUNCH: Tr = Tr::new("Essayer puis lancer", "Test, then launch");
pub const CUSTOM_LAUNCH: Tr = Tr::new("Lancer", "Launch");
pub const CUSTOM_WORKS_FOR_ME: Tr = Tr::new("Ça marche chez moi", "Works for me");
pub const CUSTOM_TRY_TITLE: Tr = Tr::new("Essai du jeu", "Game test");
pub const CUSTOM_TRY_NOTE: Tr = Tr::new(
    "L'essai vérifie le démarrage seulement. Vos fichiers ne sont pas touchés.",
    "The test only checks that the game starts. Your files are not touched.",
);
pub const CUSTOM_TRY_CANCELLED: Tr = Tr::new(
    "Essai annulé : le jeu n'est pas lancé.",
    "Test canceled: the game is not launched.",
);
pub const CUSTOM_FAILED_TITLE: Tr = Tr::new("L'essai du jeu a échoué", "The game test failed");
pub const CUSTOM_CHANGE_CORE: Tr = Tr::new("Changer de core", "Change core");
pub fn custom_change_core_hint(l: Lang) -> String {
    let title = crate::cores_ui::text::CORE_CHOICE_TITLE.get(l);
    tr!(
        l,
        "Choisissez un autre core pour ce système dans « {title} », puis relancez le jeu.",
        "Choose another core for this system in \"{title}\", then launch the game again."
    )
}
pub const CRASH_NOTICE_TITLE: Tr = Tr::new("Arrêt inattendu", "Unexpected stop");
pub const CUSTOM_BUSY: Tr = Tr::new(
    "Un essai de jeu est déjà en cours.",
    "A game test is already running.",
);

pub fn custom_accept_body(l: Lang, core: &str) -> String {
    tr!(
        l,
        "Le core « {} » n'a pas été examiné : il peut contenir des fichiers dont emu-rust ne connaît pas \
         l'origine. L'utiliser quand même ?",
        "The core \"{}\" was not examined: it may contain files whose origin emu-rust does not know. Use it anyway?",
        clean(core)
    )
}

pub fn custom_untested_body(l: Lang, game: &str, system: &str, core: &str) -> String {
    tr!(
        l,
        "« {} » est un jeu d'un système non testé ({}, core {}). Rien ne garantit qu'il démarre ni que \
         ses sauvegardes fonctionnent.",
        "\"{}\" is a game of a custom system, not tested by emu-rust ({}, core {}). There is no guarantee that \
             it will start or that its saves will work.",
        clean(game),
        clean(system),
        clean(core)
    )
}

pub fn custom_try_body(l: Lang, game: &str) -> String {
    tr!(
        l,
        "Essai de « {} » en cours (30 secondes au plus)…",
        "Testing \"{}\" (30 seconds at most)…",
        clean(game)
    )
}

/// Why no dry run was made: the launch goes on after the warning only.
pub fn custom_not_tried(l: Lang, why: Tr) -> String {
    tr!(l, "Pas d'essai : {}.", "Not tested: {}.", why.get(l))
}

pub const NOT_TRIED_ARCHIVE: Tr =
    Tr::new("le jeu est dans une archive", "the game is in an archive");
pub const NOT_TRIED_SEVERAL_FILES: Tr = Tr::new(
    "le jeu tient en plusieurs fichiers",
    "the game is made of several files",
);
pub const NOT_TRIED_NO_GAME: Tr = Tr::new(
    "la machine démarre sans jeu",
    "the machine starts without a game",
);
pub const NOT_TRIED_VFS: Tr = Tr::new(
    "l'essai ne sait pas lire les jeux de ce core",
    "the test cannot read the games of this core",
);
pub const NOT_TRIED_TOO_BIG: Tr = Tr::new(
    "le jeu est trop gros pour être copié",
    "the game is too big to be copied",
);
pub const NOT_TRIED_FAILED: Tr = Tr::new(
    "l'essai n'a pas pu être préparé",
    "the test could not be prepared",
);

pub fn custom_failed_crashed(l: Lang, code: Option<i32>) -> String {
    match code {
        Some(code) => tr!(
            l,
            "Le core s'est arrêté pendant l'essai (code {code}).",
            "The core stopped during the test (code {code})."
        ),
        None => tr!(
            l,
            "Le core s'est arrêté brutalement pendant l'essai.",
            "The core stopped abruptly during the test."
        ),
    }
}

pub const CUSTOM_FAILED_TIMEOUT: Tr = Tr::new(
    "Le core n'a pas fini l'essai en 30 secondes.",
    "The core did not finish the test within 30 seconds.",
);

pub fn custom_failed_load(l: Lang, message: &str) -> String {
    tr!(
        l,
        "Le core n'a pas pu charger le jeu : {}",
        "The core could not load the game: {}",
        clean(message)
    )
}

pub fn crash_notice(l: Lang, game: &str, core: &str, untested: bool) -> String {
    let base = tr!(
        l,
        "emu-rust s'est arrêté pendant « {} » avec {} : plantage, arrêt forcé ou coupure.",
        "emu-rust stopped during \"{}\" with {}: crash, forced quit or power outage.",
        clean(game),
        clean(core)
    );
    if untested {
        tr!(
            l,
            "{base} Ce core n'est pas testé pour ce système : essayez-en un autre.",
            "{base} This core is not tested for this system: try another one."
        )
    } else {
        base
    }
}

// ---- Systèmes non testés : Réglages (ADR 0025 §2, §9, §10) -----------------------------------------------

pub const CUSTOM_SYSTEMS_TITLE: Tr = Tr::new("Systèmes non testés", "Custom systems");
pub const CUSTOM_SYSTEMS_NOTE: Tr = Tr::new(
    "Systèmes ajoutés depuis l'écran Cores (« Ajouter un système non testé… »). Leurs jeux vont dans \
         le dossier roms/<identifiant>/ ; emu-rust ne garantit pas qu'ils fonctionnent.",
    "Systems added from the Cores screen (\"Add a custom system…\"). Their games go in the \
         roms/<identifier>/ folder; emu-rust does not guarantee that they work.",
);
pub const CUSTOM_SYSTEMS_NONE: Tr = Tr::new("Aucun système ajouté.", "No system added.");
pub const CUSTOM_EDIT: Tr = Tr::new("Modifier", "Edit");
pub const CUSTOM_DELETE: Tr = Tr::new("Supprimer", "Delete");
pub const CUSTOM_OPEN_FOLDER: Tr = Tr::new(
    "Ouvrir le dossier des définitions",
    "Open the definitions folder",
);
pub const CUSTOM_PROBLEMS_TITLE: Tr = Tr::new("Systèmes en erreur", "Systems with errors");
pub const CUSTOM_RETIRED_TITLE: Tr = Tr::new("Systèmes retirés", "Removed systems");
pub const CUSTOM_RESTORE: Tr = Tr::new("Restaurer", "Restore");
pub const CUSTOM_FORGET: Tr = Tr::new("Oublier ses jeux", "Forget its games");
pub const EDIT_DEFINITION_GONE: Tr = Tr::new(
    "Ce système a été supprimé entre-temps : rien n'est enregistré. Fermez le formulaire.",
    "This system was deleted in the meantime: nothing is saved. Close the form.",
);
pub const CUSTOM_WAITING_PUBLICATION: Tr = Tr::new(
    "Le changement s'appliquera à la fin du scan ou du rangement en cours.",
    "The change will apply when the current scan or ROM reorganization is over.",
);
pub const CUSTOM_BUSY_TASK: Tr = Tr::new(
    "Impossible pendant un scan, un rangement, la préparation d'un jeu ou une mise à jour des DAT : \
         réessayez à la fin.",
    "Not possible while scanning, organizing ROMs, preparing a game or updating the DATs: try again when it is over.",
);
pub const CUSTOM_NO_LIBRARY: Tr = Tr::new(
    "La bibliothèque est indisponible : réessayez après un redémarrage.",
    "The library is unavailable: try again after a restart.",
);

pub fn custom_system_line(l: Lang, name: &str, id: &str, cores: &[String]) -> String {
    tr!(
        l,
        "{} (roms/{}/) : {}",
        "{} (roms/{}/): {}",
        clean(name),
        clean(id),
        clean_list(cores)
    )
}

/// One refused or unreadable definition.
pub fn definition_problem(l: Lang, file: &str, error: &str) -> String {
    tr!(l, "{} : {}", "{}: {}", clean(file), clean(error))
}

/// The single line that stands for every definition beyond the bound.
pub fn too_many_definitions(l: Lang, count: usize, bound: usize) -> String {
    let s = plural(l, count as u64);
    tr!(
        l,
        "{count} définition{s} ignorée{s} au-delà de {bound}",
        "{count} definition{s} ignored beyond {bound}"
    )
}

pub const TOO_MANY_HINT: Tr = Tr::new(
    "Retirez des définitions du dossier pour que les suivantes soient lues.",
    "Remove definitions from the folder so that the next ones are read.",
);
pub const TOO_MANY_LIST: Tr = Tr::new("Fichiers ignorés", "Ignored files");

pub fn retired_removed_line(l: Lang, id: &str) -> String {
    tr!(l, "{} : retiré par vous", "{}: removed by you", clean(id))
}

pub fn retired_replaced_line(l: Lang, id: &str, official: Option<&str>) -> String {
    match official {
        Some(name) => tr!(
            l,
            "{} : remplacé par {}",
            "{}: replaced by {}",
            clean(id),
            clean(name)
        ),
        None => tr!(
            l,
            "{} : remplacé par un système officiel",
            "{}: replaced by an official system",
            clean(id)
        ),
    }
}

pub const RETIRED_REPLACED_NOTE: Tr = Tr::new(
    "Seule l'annulation du rangement qui a fait la bascule le rend.",
    "Only undoing the reorganization that made the switch brings it back.",
);

pub fn custom_switch_open(l: Lang, id: &str) -> String {
    tr!(
        l,
        "Une bascule de « {} » vers un système officiel est en cours ou à terminer : terminez-la d'abord.",
        "A switch of \"{}\" to an official system is in progress or to be finished: finish it first.",
        clean(id)
    )
}

pub fn custom_switch_unreadable(l: Lang, error: &str) -> String {
    tr!(
        l,
        "Le journal des rangements n'a pas pu être lu ({}) : le système n'est pas modifié.",
        "The organizing journal could not be read ({}): the system is not modified.",
        clean(error)
    )
}

pub fn custom_write_failed(l: Lang, error: &str) -> String {
    tr!(
        l,
        "La définition n'a pas pu être écrite : {}. Vérifiez le dossier des définitions et réessayez.",
        "The definition could not be written: {}. Check the definitions folder and try again.",
        clean(error)
    )
}

pub const CONFIRM_DELETE_TITLE: Tr = Tr::new("Supprimer le système", "Delete the system");
pub const CONFIRM_DELETE_YES: Tr = Tr::new("Supprimer", "Delete");
pub const CONFIRM_CANCEL: Tr = Tr::new("Annuler", "Cancel");

pub fn confirm_delete_body(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Supprimer « {} » ? Ses fichiers et ses sauvegardes ne sont pas touchés ; ses jeux restent dans \
         la bibliothèque, masqués. « Restaurer » (Systèmes retirés) les fait revenir.",
        "Delete \"{}\"? Its files and its saves are not touched; its games stay in the library, hidden. \
         \"Restore\" (Removed systems) brings them back.",
        clean(name)
    )
}

pub const CONFIRM_UNCERTAIN_TITLE: Tr = Tr::new(
    "Supprimer un système au même identifiant qu'un officiel",
    "Delete a system with the same identifier as an official one",
);
pub const CONFIRM_UNCERTAIN_YES: Tr = Tr::new(
    "Oublier ses jeux et supprimer",
    "Forget its games and delete",
);

pub fn confirm_uncertain_body(l: Lang, name: &str, official: &str) -> String {
    tr!(
        l,
        "« {} » a le même identifiant que le système officiel « {} » : ses jeux apparaîtraient sous ce \
         système. La suppression oublie donc ses jeux dans la bibliothèque (vos fichiers ne sont pas \
         touchés ; les jeux du système officiel sont gardés).",
        "\"{}\" has the same identifier as the official system \"{}\": its games would show up under \
         that system. Deleting it therefore forgets its games in the library (your files are not \
         touched; the games of the official system are kept).",
        clean(name),
        clean(official)
    )
}

pub const UNCERTAIN_GAMES_TITLE: Tr = Tr::new(
    "Des jeux sont encore dans le dossier",
    "There are still games in the folder",
);

pub fn uncertain_games_body(l: Lang, id: &str, files: &[String], more: bool) -> String {
    let mut list = files
        .iter()
        .map(|f| clean(f))
        .collect::<Vec<_>>()
        .join("\n");
    if more {
        list.push_str("\n…");
    }
    tr!(
        l,
        "Déplacez ces fichiers hors de roms/{}/ (ou supprimez-les), puis recommencez. Une archive qui ne \
         peut pas être lue est comptée comme un jeu.\n{list}",
        "Move these files out of roms/{}/ (or delete them), then start again. An archive that cannot be \
         read counts as a game.\n{list}",
        clean(id)
    )
}

pub const OPEN_GAMES_FOLDER: Tr = Tr::new("Ouvrir le dossier", "Open the folder");
pub const CONFIRM_FORGET_TITLE: Tr = Tr::new(
    "Oublier les jeux du système",
    "Forget the games of the system",
);

/// `frozen_only`: a system with this id is active, so only the games it does not recognize are forgotten.
pub fn confirm_forget_body(l: Lang, id: &str, frozen_only: bool) -> String {
    if frozen_only {
        return tr!(
            l,
            "Un système actif porte le même identifiant que « {} » : seuls les jeux qu'il ne reconnaît pas \
         (gardés, masqués) sont oubliés dans la bibliothèque, favoris, historique et jaquettes compris ; \
         ses propres jeux ne sont pas touchés. Vos fichiers ne sont pas touchés. Cette action est \
         définitive.",
            "An active system has the same identifier as \"{}\": only the games it does not recognize (kept, \
         hidden) are forgotten in the library, including favorites, history and covers; its own games \
         are not touched. Your files are not touched. This cannot be undone.",
            clean(id)
        );
    }
    tr!(
        l,
        "Oublier tous les jeux de « {} » dans la bibliothèque (favoris, historique et jaquettes compris) \
         ? Vos fichiers ne sont pas touchés. Cette action est définitive.",
        "Forget all the games of \"{}\" in the library (including favorites, history and covers)? Your \
         files are not touched. This cannot be undone.",
        clean(id)
    )
}

pub const CONFIRM_FORGET_YES: Tr = Tr::new("Oublier ses jeux", "Forget its games");

pub fn custom_deleted(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Système « {} » supprimé : ses jeux sont masqués.",
        "System \"{}\" deleted: its games are hidden.",
        clean(name)
    )
}

pub fn custom_restored(l: Lang, id: &str) -> String {
    tr!(
        l,
        "Système « {} » restauré.",
        "System \"{}\" restored.",
        clean(id)
    )
}

pub fn custom_forgotten(l: Lang, id: &str) -> String {
    tr!(
        l,
        "Jeux de « {} » oubliés.",
        "Games of \"{}\" forgotten.",
        clean(id)
    )
}

pub fn custom_saved(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Système « {} » enregistré.",
        "System \"{}\" saved.",
        clean(name)
    )
}

pub const EDIT_TITLE: Tr = Tr::new("Modifier le système", "Edit the system");
pub const EDIT_NAME: Tr = Tr::new("Nom", "Name");
pub const EDIT_EXTENSIONS: Tr = Tr::new(
    "Extensions (séparées par des virgules)",
    "Extensions (separated by commas)",
);
pub const EDIT_SCREENSCRAPER: Tr = Tr::new("Numéro ScreenScraper", "ScreenScraper number");
pub const EDIT_IGDB: Tr = Tr::new("Numéro IGDB", "IGDB number");
pub const EDIT_CORES: Tr = Tr::new(
    "Cores (le premier est utilisé)",
    "Cores (the first one is used)",
);
pub const EDIT_FIRMWARE: Tr = Tr::new(
    "Ne plus avertir pour ces fichiers système",
    "Stop warning about these system files",
);
/// Shown before a change of the box « this is a computer » is saved (design v8.6 §4).
pub const NATURE_TO_COMPUTER: Tr = Tr::new(
    "Une version 8.5 ou plus ancienne ne pourra plus lire cette machine. Les états sauvegardés faits jusqu'ici ne se \
     chargeront plus. Les sauvegardes et ce que les jeux ont écrit sont gardés. Certains jeux en archive repartiront \
     sur une nouvelle copie ; l'ancienne est gardée et reprise si vous revenez en arrière.",
    "Version 8.5 and older will no longer be able to read this machine. Save states made until now will no longer \
     load. Saves and what the games have written are kept. Some games in archives will start again from a new \
     working copy; the old one is kept and used again if you change the box back.",
);
pub const NATURE_TO_CONSOLE: Tr = Tr::new(
    "Les disquettes ne seront plus regroupées et le clavier ne sera plus réservé au jeu. Ce que les jeux ont écrit \
     est gardé. Certains jeux en archive repartiront sur une nouvelle copie ; l'ancienne est gardée et reprise si \
     vous revenez en arrière.",
    "Floppy disks will no longer be grouped and the keyboard will no longer be reserved for the game. What the games \
     have written is kept. Some games in archives will start again from a new working copy; the old one is kept and \
     used again if you change the box back.",
);
/// Added to the above when a computer with `img` becomes a console, which does not take it.
pub const NATURE_LOSES_IMG: Tr = Tr::new(
    "Les jeux en .img ne seront plus dans la bibliothèque : leurs favoris et leur historique seront perdus. Les \
     fichiers restent en place.",
    "Games in .img will no longer be in the library: their favorites and play history will be lost. The files stay \
     where they are.",
);
/// A machine ticked as a computer lacks `img`, which its core reads.
pub const NATURE_OFFERS_IMG: Tr = Tr::new(
    "Ce core lit aussi les images de disque dur (.img) : « Recalculer depuis le core » les ajoute.",
    "This core also reads hard disk images (.img): \"Recalculate from the core\" adds them.",
);
pub const EDIT_SAVE: Tr = Tr::new("Enregistrer", "Save");
pub const EDIT_CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const EDIT_RECALC: Tr = Tr::new("Recalculer depuis le core", "Recalculate from the core");
pub const EDIT_SEARCH_DAT: Tr = Tr::new(
    "Chercher la base d'identification",
    "Find the identification database",
);
pub const EDIT_UP: Tr = Tr::new("Monter", "Move up");
pub const EDIT_DOWN: Tr = Tr::new("Descendre", "Move down");
pub const EDIT_REMOVE_CORE: Tr = Tr::new("Retirer", "Remove");
pub const EDIT_NO_DATABASE: Tr = Tr::new(
    "Ce système n'a pas de nom de base libretro : aucune base ni jaquette n'est cherchée en ligne.",
    "This system has no libretro database name: no database or cover is searched for online.",
);
pub const EDIT_NUMBER_INVALID: Tr = Tr::new(
    "Un numéro doit être un entier positif (ou vide).",
    "A number must be a positive integer (or empty).",
);
pub const EDIT_NO_CORE: Tr = Tr::new("Gardez au moins un core.", "Keep at least one core.");

pub fn edit_validation(l: Lang, error: &str) -> String {
    tr!(
        l,
        "Définition refusée : {}.",
        "Definition refused: {}.",
        clean(error)
    )
}

pub const TASK_INTERRUPTED: Tr = Tr::new("tâche interrompue", "task interrupted");
pub const RECALC_RUNNING: Tr = Tr::new("Lecture du core en cours…", "Reading the core…");
pub const SEARCH_RUNNING: Tr = Tr::new(
    "Recherche de la base en cours…",
    "Looking for the database…",
);

pub fn recalc_done(l: Lang, name: &str, extensions: &[String]) -> String {
    tr!(
        l,
        "« {} » : extensions relues dans le core ({}). Enregistrez pour les garder.",
        "\"{}\": extensions read again from the core ({}). Save to keep them.",
        clean(name),
        clean_list(extensions)
    )
}

pub const RECALC_NEEDS_CORE: Tr = Tr::new(
    "Le core n'est pas installé : installez-le depuis l'écran Cores, puis recalculez.",
    "The core is not installed: install it from the Cores screen, then recalculate.",
);

pub fn recalc_failed(l: Lang, why: &str) -> String {
    tr!(
        l,
        "Le core n'a pas pu être lu : {}",
        "The core could not be read: {}",
        clean(why)
    )
}

pub fn search_found(l: Lang, sources: &[&str]) -> String {
    tr!(
        l,
        "Base trouvée ({}). La définition est enregistrée avec ce que vous avez saisi, puis la base est importée.",
        "Database found ({}). The definition is saved with what you entered, then the database is imported.",
        sources.join(", ")
    )
}

pub const SEARCH_IMPORT_LATER: Tr = Tr::new(
    "Une mise à jour des DAT est en cours : la base trouvée sera importée à la prochaine mise à jour.",
    "An update of the DATs is running: the database found will be imported at the next update.",
);

pub const SEARCH_NOT_FOUND: Tr = Tr::new(
    "Aucune base d'identification trouvée pour ce nom.",
    "No identification database found for this name.",
);

pub const LIST_NOT_A_LIST: Tr = Tr::new(
    "la réponse reçue n'est pas une liste de jeux",
    "the answer is not a list of games",
);
pub const EDIT_UPDATE_LISTS: Tr = Tr::new("Mettre à jour les listes", "Update the lists");

/// Why a definition is refused; always in English, except for the arcade machine and the number of cores.
pub fn definition_error(l: Lang, error: &DefinitionError) -> String {
    match error {
        DefinitionError::ArcadeIdTaken(name) => tr!(
            l,
            "l'identifiant « arcade » est déjà pris par la machine « {} ». Supprimez-la, puis ajoutez de nouveau \
             le core",
            "the identifier \"arcade\" is already taken by the machine \"{}\". Delete it, then add the core again",
            clean(name)
        ),
        DefinitionError::NotForArcade(field) => tr!(
            l,
            "la machine Arcade n'accepte pas le champ « {field} »",
            "the Arcade machine does not take the field \"{field}\""
        ),
        DefinitionError::TooManyCores => tr!(l, "trop de cores", "too many cores"),
        other => other.to_string(),
    }
}

/// Such as the sign-in page of a network. Follows « : ».
pub const SEARCH_NOT_A_DAT: Tr = Tr::new(
    "la réponse reçue n'est pas un DAT avec des jeux",
    "the answer is not a DAT with games",
);

pub fn search_failed(l: Lang, why: &str) -> String {
    tr!(
        l,
        "La recherche a échoué : {}. Vérifiez la connexion et réessayez.",
        "The search failed: {}. Check the connection and try again.",
        clean(why)
    )
}

pub const EDIT_CD_EXTENSIONS_ONLY: Tr = Tr::new(
    "Cette machine lit des CD : seulement cue, chd et iso.",
    "This machine reads CDs: only cue, chd and iso.",
);
pub const EDIT_CARTRIDGE_EXTENSIONS_ONLY: Tr = Tr::new(
    "Cette machine lit des cartouches : cue, chd et iso sont réservées aux machines à CD.",
    "This machine reads cartridges: cue, chd and iso are for CD machines.",
);

pub fn added_database_found(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Base d'identification trouvée pour « {} » : elle est importée, puis les jeux sont scannés à nouveau.",
        "Identification database found for \"{}\": it is imported, then the games are scanned again.",
        clean(name)
    )
}

pub fn added_database_not_found(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Aucune base d'identification trouvée pour « {} ». Relancez la recherche dans Réglages > Systèmes non testés.",
        "No identification database found for \"{}\". Search again in Settings > Custom systems.",
        clean(name)
    )
}

pub fn added_database_changed(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Le nom de base de « {} » a changé pendant la recherche. Relancez-la dans Réglages > Systèmes non testés.",
        "The database name of \"{}\" changed during the search. Search again in Settings > Custom systems.",
        clean(name)
    )
}

pub fn added_database_failed(l: Lang, name: &str, why: &str) -> String {
    tr!(
        l,
        "La base d'identification de « {} » n'a pas pu être cherchée : {}. Réessayez dans Réglages > Systèmes non testés.",
        "The identification database of \"{}\" could not be searched for: {}. Try again in Settings > Custom systems.",
        clean(name),
        clean(why)
    )
}

// ---- Systèmes non testés : ajout terminé ------------------------------------------------------------------

pub const ADDED_TITLE: Tr = Tr::new("Système ajouté", "System added");
pub const JOINED_TITLE: Tr = Tr::new("Core ajouté", "Core added");
pub const ADDED_OK: Tr = Tr::same("OK");

/// A core joined the arcade machine, which was already there.
pub fn joined_arcade_body(l: Lang, core: &str) -> String {
    let core = clean(core);
    tr!(
        l,
        "{core} a rejoint la machine Arcade. Ses jeux restent dans le dossier roms/arcade/.",
        "{core} joined the Arcade machine. Its games stay in the roms/arcade/ folder."
    )
}

pub fn added_body(l: Lang, names: &[String], ids: &[String], existing: &[String]) -> String {
    let folders = ids
        .iter()
        .map(|id| format!("roms/{}/", clean(id)))
        .collect::<Vec<_>>()
        .join(", ");
    let mut body = tr!(
        l,
        "{} : ajouté. Déposez vos jeux dans {folders}. Ce système n'est pas testé : un avertissement \
         s'affiche au premier lancement de chaque jeu.",
        "{}: added. Put your games in {folders}. This system is not tested: a warning is shown at the \
         first launch of each game.",
        clean_list(names)
    );
    if !existing.is_empty() {
        let list = existing
            .iter()
            .map(|id| format!("roms/{}/", clean(id)))
            .collect::<Vec<_>>()
            .join(", ");
        body.push_str(&tr!(
            l,
            " Le dossier {list} existait déjà : ses fichiers sont pris en compte au scan.",
            " The folder {list} already existed: its files are included in the scan."
        ));
    }
    body
}

pub fn add_failed(l: Lang, error: &str) -> String {
    tr!(
        l,
        "Le système n'a pas pu être ajouté : {}. Vérifiez le dossier des définitions et réessayez.",
        "The system could not be added: {}. Check the definitions folder and try again.",
        clean(error)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_done_mentions_cautious_scan_only_when_set() {
        let mut r = ScanReport::default();
        assert!(!scan_done(Lang::Fr, &r).contains(SCAN_CAUTIOUS.get(Lang::Fr)));
        r.cautious = true;
        assert!(scan_done(Lang::Fr, &r).contains(SCAN_CAUTIOUS.get(Lang::Fr)));
    }

    #[test]
    fn scan_done_mentions_marker_failure_only_when_set() {
        let mut r = ScanReport::default();
        assert!(!scan_done(Lang::Fr, &r).contains(SCAN_MARKER_FAILED.get(Lang::Fr)));
        r.marker_failed = true;
        assert!(scan_done(Lang::Fr, &r).contains(SCAN_MARKER_FAILED.get(Lang::Fr)));
    }

    #[test]
    fn an_unclassified_archive_may_be_a_cd() {
        for name in ["Dune.zip", "Dune.7Z"] {
            assert_eq!(
                unclassified_line(Lang::Fr, Path::new(name)),
                format!(
                    "{name} : rangez ce fichier dans roms/<système>/ (un CD : roms/megacd/, roms/psx/ ou roms/3do/)"
                )
            );
        }
        let other = unclassified_line(Lang::Fr, Path::new("Dune.zzz"));
        assert!(other.ends_with("dans roms/<système>/"), "{other}");
    }

    #[test]
    fn extracted_cds_are_counted_in_the_unit_of_the_cache() {
        assert_eq!(discs_extracted(Lang::Fr, 0, 0), "CD extraits : 0 (0 Mo)");
        assert_eq!(
            discs_extracted(Lang::Fr, 1, 999_999_999),
            "CD extraits : 1 (1000 Mo)"
        );
        assert_eq!(
            discs_extracted(Lang::Fr, 3, 1_449_000_000),
            "CD extraits : 3 (1,4 Go)"
        );
        assert_eq!(discs_cleared(Lang::Fr, 0, 0, 0, 0), "Aucun CD supprimé.");
        assert_eq!(discs_cleared(Lang::Fr, 0, 5_000_000, 0, 0), "5 Mo libérés.");
        assert_eq!(
            discs_cleared(Lang::Fr, 1, 5_000_000, 2, 1),
            "1 CD supprimé, 5 Mo libérés. 2 CD gardés : partie en cours ou CD occupé. 1 CD gardé : le dossier contient \
             un fichier que vous avez ajouté."
        );
    }

    #[test]
    fn counts_and_sizes_follow_the_language() {
        assert_eq!(
            discs_extracted(Lang::En, 3, 1_449_000_000),
            "Extracted CDs: 3 (1.4 GB)"
        );
        assert_eq!(
            discs_cleared(Lang::En, 1, 5_000_000, 2, 1),
            "1 CD deleted, 5 MB freed. 2 CDs kept: game in progress or CD in use. 1 CD kept: the folder contains a file \
             that you added."
        );
        assert_eq!(scan_errors_title(Lang::En, 1), "1 skipped file");
        assert_eq!(scan_errors_title(Lang::En, 2), "2 skipped files");
    }

    #[test]
    fn empty_states_say_what_to_do() {
        for hint in [
            EMPTY_NO_FILES_HINT,
            NO_MATCH_HINT,
            EMPTY_FAVORITES_HINT,
            EMPTY_RECENT_HINT,
            EMPTY_CORES_HINT,
        ] {
            assert!(!hint.get(Lang::Fr).is_empty());
        }
        assert!(empty_hint(Lang::Fr, Path::new("/x/roms")).contains("scan"));
        assert!(EMPTY_FAVORITES_HINT.get(Lang::Fr).contains('F'));
        assert!(EMPTY_NO_FILES_HINT.get(Lang::Fr).contains("rescann"));
        assert!(NO_MATCH_CLEAR.get(Lang::Fr).contains("filtre"));
    }

    #[test]
    fn error_messages_carry_an_action() {
        let acts = ["Vérifiez", "Relancez", "réessayez", "rescannez"];
        for msg in [
            scan_failed(Lang::Fr, "x"),
            dat_failed(Lang::Fr, "x"),
            launch_failed(Lang::Fr, "Jeu", "x"),
            DB_UNAVAILABLE.get(Lang::Fr).to_owned(),
        ] {
            assert!(acts.iter().any(|a| msg.contains(a)), "{msg}");
        }
    }
}
