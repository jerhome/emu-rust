//! User-facing strings of the library screens, in one place for a future translation.

use std::path::Path;

use emu_library::ScanReport;

use crate::lang::{Lang, Tr, tr};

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

pub const SEARCH_HINT: &str = "Rechercher (/ ou Ctrl+F)";
pub const ALL_SYSTEMS: &str = "Tous";
pub const VIEW_ALL: &str = "Tous les jeux";
pub const VIEW_FAVORITES: &str = "Favoris";
pub const VIEW_RECENT: &str = "Récemment joués";
pub const SORT_TITLE: &str = "Tri : titre";
pub const SORT_LAST_PLAYED: &str = "Tri : dernière partie";

pub const FIRMWARE_IMPORT: &str = "Importer…";
pub const FIRMWARE_STATE_MISSING: Tr = Tr::new("absent", "missing");
pub const FIRMWARE_STATE_WRONG: Tr = Tr::new(
    "présent, md5 inattendu (autre version)",
    "present, unexpected md5 (another version)",
);
pub const FIRMWARE_STATE_UNVERIFIED: Tr = Tr::new(
    "présent, non vérifié (md5 inconnu)",
    "present, not verified (unknown md5)",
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

pub const SCAN: &str = "Scanner";
pub const SCAN_CANCEL: &str = "Arrêter le scan";
pub const CORES: &str = "Cores";
pub const SETTINGS: &str = "Réglages";
pub const QUIT: &str = "Quitter";
pub const FAVORITE_MARK: &str = "★";
pub const BADGE_32X: &str = "32X";
pub const NOTE_32X: &str = "CD Mega CD 32X : lancé avec le core picodrive (BIOS Mega CD requis, BIOS 32X intégrés au core).";
pub const HOME_HINT: &str = "Flèches : choisir un jeu · Entrée : jouer · F : favori · / : rechercher · \
                             Tab : barre du haut · Échap : effacer la recherche";

pub const EMPTY_LIBRARY: &str = "Aucun jeu dans la bibliothèque.";
pub const EMPTY_ADD_FOLDER: &str = "Ouvrir les réglages des dossiers";
pub const EMPTY_SCAN: &str = "Scanner maintenant";
pub const EMPTY_NO_FILES: &str = "Aucun jeu trouvé dans les dossiers scannés.";
pub const EMPTY_NO_FILES_HINT: &str = "Formats reconnus : .zip, .7z, .sfc, .smc, .nes, .gb, .gbc, .gba, .md, \
                                       .sms, .gg, .n64, .iso, .cue, .chd, .adf, .d64… Vérifiez le dossier, \
                                       puis rescannez.";
pub const EMPTY_RESCAN: &str = "Rescanner";
pub const NO_MATCH: &str = "Aucun jeu ne correspond aux filtres.";
pub const NO_MATCH_HINT: &str = "Essayez d'autres mots ou retirez le filtre.";
pub const NO_MATCH_CLEAR: &str = "Effacer le filtre";
pub const EMPTY_FAVORITES: &str = "Aucun favori pour l'instant.";
pub const EMPTY_FAVORITES_HINT: &str =
    "Sélectionnez un jeu dans « Tous » et appuyez sur F pour l'ajouter.";
pub const EMPTY_RECENT: &str = "Aucun jeu lancé récemment.";
pub const EMPTY_RECENT_HINT: &str = "Lancez un jeu : il apparaîtra ici.";
pub const EMPTY_CORES_HINT: &str =
    "Il faut aussi un core par système : installez-les depuis l'écran Cores.";
pub const EMPTY_CORES_BUTTON: &str = "Ouvrir l'écran Cores";
pub const LAUNCH_FIX: &str =
    "Vérifiez que le fichier existe et que le core est installé (écran Cores), puis réessayez.";
pub const NO_DAT: &str = "Aucune base de jeux (DAT) importée : les jeux portent le nom de leur fichier. \
                          Réglages › Mettre à jour la base (DAT).";
pub const DB_UNAVAILABLE: &str = "Bibliothèque indisponible : les jeux ne peuvent pas être listés. \
                                  Relancez l'application ; si cela persiste, consultez le Journal (Réglages).";
pub const COVERS_DISABLED: Tr = Tr::new(
    "Jaquettes : téléchargement désactivé (seules les jaquettes déjà en cache s'affichent).",
    "Covers: download turned off (only the covers already in the cache are shown).",
);
pub const COVERS_ENABLE: Tr = Tr::new(
    "Activer le téléchargement des jaquettes",
    "Turn on the download of covers",
);
pub fn covers_offline(l: Lang) -> String {
    tr!(
        l,
        "Jaquettes : hors ligne (cache seulement). Pour réessayer : Réglages › « {} ».",
        "Covers: offline (cache only). To retry: Settings › \"{}\".",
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

pub const LAUNCH_INSTALL_TITLE: &str = "Core manquant";
pub const LAUNCH_INSTALL: &str = "Installer";
pub const LAUNCH_CANCEL: &str = "Annuler";
pub const LAUNCH_ANYWAY: &str = "Lancer quand même";
pub const LAUNCH_FIRMWARE_TITLE: &str = "BIOS manquant";
pub const LAUNCH_REINSTALL: &str = "Réinstaller";
pub const LAUNCH_FAILED_TITLE: &str = "Lancement impossible";
pub const OK: &str = "OK";
pub const NO_MANAGER: &str =
    "Gestionnaire de cores indisponible sur cette plate-forme : lancer avec --core et --rom.";
pub const FIRMWARE_NOTE: &str =
    "Les BIOS ne sont jamais téléchargés : copiez-les dans le dossier des BIOS.";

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
    "Télécharge les DAT No-Intro de libretro-database (seulement s'ils ont changé).",
    "Downloads the No-Intro DATs of libretro-database (only if they changed).",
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
pub const CORES_LINK: Tr = Tr::new("Gestion des cores…", "Manage cores…");
pub const SETTINGS_HINT: Tr = Tr::new(
    "Tab / flèches : naviguer · Entrée ou Espace : valider · Échap : retour",
    "Tab / arrow keys: move · Enter or Space: select · Esc: back",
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

pub fn scan_done(r: &ScanReport) -> String {
    let mut s = format!(
        "Scan terminé : {} ajoutés, {} mis à jour, {} inchangés, {} retirés",
        r.added, r.updated, r.unchanged, r.removed
    );
    if !r.errors.is_empty() {
        s.push_str(&format!(", {} fichiers non lus", r.errors.len()));
    }
    if r.unclassified > 0 {
        s.push_str(&format!(", {} fichiers non classés", r.unclassified));
    }
    if r.ignored_mixed_archives > 0 {
        s.push_str(&format!(
            ", {} archives ignorées (images de deux ordinateurs différents)",
            r.ignored_mixed_archives
        ));
    }
    if !r.missing_roots.is_empty() {
        let roots: Vec<String> = r
            .missing_roots
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        s.push_str(&format!(
            " · dossiers absents (jeux conservés) : {}",
            roots.join(", ")
        ));
    }
    if r.cautious {
        s.push_str(" · ");
        s.push_str(SCAN_CAUTIOUS);
    }
    if r.marker_failed {
        s.push_str(" · ");
        s.push_str(SCAN_MARKER_FAILED);
    }
    s
}

/// Shown when the "scan in progress" marker could not be written or removed.
pub const SCAN_MARKER_FAILED: &str = "Le fichier de suivi du scan n'a pas pu être écrit ou retiré (<base>.scanning, à côté de la bibliothèque) : vérifiez les droits du dossier, sinon les scans suivants resteront prudents.";

/// Shown after a scan that followed an abrupt stop: nothing was purged.
pub const SCAN_CAUTIOUS: &str = "Le scan précédent avait été interrompu : les jeux dont le fichier est absent sont conservés jusqu'au prochain scan.";

pub fn scan_failed(e: &str) -> String {
    format!(
        "Scan impossible : {e}. Vérifiez que le dossier existe et est lisible (Réglages › Dossiers de ROMs), puis rescannez."
    )
}

pub fn recovered(quarantined: &Path) -> String {
    format!(
        "La base de la bibliothèque était endommagée : elle a été mise de côté ({}) et recréée. \
         Favoris et historique sont perdus ; un scan reconstruit la liste.",
        quarantined.display()
    )
}

pub fn db_error(e: &str) -> String {
    format!("{DB_UNAVAILABLE} {e}")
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
    tr!(
        l,
        "Import du DAT impossible : {e}. Vérifiez le fichier ou votre connexion, puis réessayez (Réglages › Bases d'identification).",
        "Cannot import the DAT: {e}. Check the file or your connection, then try again (Settings › Identification databases)."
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

pub fn dat_info(l: Lang, entries: u64, date: &str) -> String {
    tr!(
        l,
        "{entries} entrées, importé le {date}",
        "{entries} entries, imported on {date}"
    )
}

pub fn install_question(core: &str, game: &str) -> String {
    let (core, game) = (clean(core), clean(game));
    format!(
        "Aucun core installé ne lance « {game} ». Installer le core recommandé « {core} » ? \
         L'écran Cores affiche la progression ; relancez le jeu ensuite."
    )
}

pub fn install_question_32x(core: &str, game: &str) -> String {
    let (core, game) = (clean(core), clean(game));
    format!(
        "« {game} » est un CD Mega CD 32X : seul le core « {core} » émule la 32X \
         (genesis_plus_gx ne lance que le Mega CD). Installer « {core} » ? \
         L'écran Cores affiche la progression ; relancez le jeu ensuite."
    )
}

pub fn firmware_question(game: &str, files: &[String]) -> String {
    format!(
        "« {} » demande des BIOS absents ou différents : {}. Le jeu peut ne pas démarrer.",
        clean(game),
        clean_list(files)
    )
}

pub fn firmware_warning(files: &[String]) -> String {
    format!("BIOS facultatifs absents : {}", clean_list(files))
}

pub fn tampered(core: &str) -> String {
    let core = clean(core);
    format!(
        "Le core « {core} » a été modifié depuis son installation : il n'est pas chargé. \
         Le réinstaller ?"
    )
}

pub fn game_failed(game: &str, e: &str) -> String {
    format!("« {} » : {}", clean(game), clean(e))
}

/// A launch that failed for a reason the user can act on: what happened + what to do.
pub fn launch_failed(game: &str, e: &str) -> String {
    format!("{} {LAUNCH_FIX}", game_failed(game, e))
}

pub fn root_duplicate(l: Lang, path: &str) -> String {
    tr!(
        l,
        "{path} est déjà dans la liste.",
        "{path} is already in the list."
    )
}

pub fn save_failed(l: Lang, e: &str) -> String {
    tr!(
        l,
        "Réglages non enregistrés : {e}",
        "Settings not saved: {e}"
    )
}

pub fn empty_hint(roms: &Path) -> String {
    format!(
        "Copiez vos ROMs dans {} (ou ajoutez un dossier dans les Réglages), puis lancez un scan.",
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

pub fn dat_downloading(l: Lang, system: &str, done: usize, total: usize) -> String {
    tr!(
        l,
        "Base de jeux : {} ({}/{total})…",
        "Game database: {} ({}/{total})…",
        clean(system),
        done + 1
    )
}

pub fn dat_download_done(
    l: Lang,
    updated: usize,
    unchanged: usize,
    failed: &[(String, String)],
    offline: bool,
) -> String {
    let mut s = tr!(
        l,
        "Base de jeux : {updated} DAT mis à jour, {unchanged} inchangés",
        "Game database: {updated} DAT updated, {unchanged} unchanged"
    );
    if !failed.is_empty() {
        let names: Vec<String> = failed
            .iter()
            .map(|(n, e)| format!("{} ({})", clean(n), clean(e)))
            .collect();
        s.push_str(&tr!(l, " · échecs : {}", " · failed: {}", names.join(", ")));
    }
    if offline {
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

pub const BIOS_INSTALL_AND_LAUNCH: &str = "Installer et lancer";
pub const DESKTOP_BUTTON: &str = "Bureau Atari ST";
pub const AMIGA_DESKTOP_BUTTON: &str = "Workbench / AROS";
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
pub const CPC_BASIC_BUTTON: &str = "Amstrad CPC (BASIC)";
pub const C64_BASIC_BUTTON: &str = "Commodore 64 (BASIC)";
pub const OPEN_ROM_FOLDER: &str = "Ouvrir le dossier des ROMs";

// ---- 3.0 : BIOS avant lancement, dossier des ROMs, fichiers non classés (design v3.0 §2) -------------------

pub const FALLBACK_CONTINUE: &str = "Continuer avec la ROM intégrée";
pub const USE_FALLBACK: &str = "Utiliser la ROM intégrée";
pub const FALLBACK_NOTE: &str = "Cet avertissement n'est affiché qu'une fois par jeu. Importer le fichier \
                                 d'origine le copie dans le dossier ci-dessus (vérifié par son empreinte).";

pub fn fallback_title(wanted: &str) -> String {
    if wanted.to_ascii_lowercase().starts_with("kick") {
        format!("Pas de Kickstart ({wanted})")
    } else {
        format!("BIOS absent ({wanted})")
    }
}

/// `others`: files of the same table present (a BIOS of another region, design v7.0 §2.1).
pub fn fallback_body(game: &str, label: &str, wanted: &str, others: &[String]) -> String {
    if !crate::ui::text::is_kickstart(wanted) {
        let others: Vec<String> = others.iter().map(|o| clean(o)).collect();
        return format!(
            "« {} » : {}",
            clean(game),
            crate::ui::text::core_fallback_warning(
                Lang::Fr,
                &clean(label),
                &clean(wanted),
                &others
            )
        );
    }
    format!(
        "« {} » attend {wanted}, absent du dossier des BIOS. Le jeu démarrera avec {} : la compatibilité est \
         limitée (beaucoup de jeux demandent le Kickstart d'origine).",
        clean(game),
        clean(label)
    )
}

pub fn wrong_firmware_body(game: &str, wanted: &str) -> String {
    format!(
        "« {} » attend {wanted} : le fichier présent ne correspond à aucune version connue. Le jeu peut ne pas \
         démarrer.",
        clean(game)
    )
}

pub fn unreadable_firmware_body(wanted: &str, error: &str) -> String {
    format!("{wanted} est illisible : {}", clean(error))
}

pub fn game_options_failed(e: &str) -> String {
    format!("Options du jeu non enregistrées : {}", clean(e))
}

pub const FOLDER_OPENED: &str = "Dossier des ROMs ouvert dans le gestionnaire de fichiers.";
pub const FOLDER_CHOOSE: &str = "Quel dossier ouvrir ?";
pub const FOLDER_TITLE: &str = "Dossier des ROMs";
pub const FOLDER_CONTAINER: &str = "emu-rust tourne dans un conteneur Docker : le dossier ne peut pas s'ouvrir \
                                    ici. Déposez vos jeux dans ce dossier du conteneur (par exemple avec \
                                    « docker cp »), ou montez un dossier de votre ordinateur sur /data/roms \
                                    (variable EMU_HOST_ROMS_DIR de compose.yaml), puis lancez « Scanner ».";
pub const FOLDER_NO_MANAGER: &str =
    "Aucun gestionnaire de fichiers n'a pu ouvrir le dossier. Le voici :";
pub const FOLDER_HOST_UNKNOWN: &str =
    "Aucun dossier de l'hôte n'est monté (EMU_HOST_ROMS_DIR absent).";

pub fn folder_host(hint: &str) -> String {
    format!("Sur votre ordinateur, ce dossier est : {}", clean(hint))
}

pub fn unclassified_title(n: usize) -> String {
    format!("{n} fichier(s) non classé(s)")
}

pub const UNCLASSIFIED_HELP: &str = "Ces fichiers ont une extension commune à plusieurs systèmes et ne figurent \
                                     dans aucune base : rangez chacun dans le dossier de son système, puis \
                                     relancez « Scanner ».";
pub const UNCLASSIFIED_SHOW: &str = "Voir les fichiers non classés";

pub const SCAN_ERRORS_SHOW: &str = "Voir les fichiers non lus";
pub const SCAN_ERRORS_HELP: &str =
    "Le scan n'a pas pu lire ces fichiers ou n'y a reconnu aucun jeu. Raison pour chacun :";

pub fn scan_errors_title(n: usize) -> String {
    format!("{n} fichier(s) non lu(s)")
}

pub fn scan_errors_more(n: usize) -> String {
    format!("… et {n} autre(s) : voir le Journal, filtre « Tout »")
}

/// One unclassified file and the folders it may go to (`roms/<id>/` of every system accepting its extension).
pub fn unclassified_line(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let ids: Vec<String> = emu_library::systems()
        .iter()
        .filter(|s| s.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)))
        .map(|s| format!("roms/{}/", s.id))
        .collect();
    let advice = if ids.is_empty() {
        let any = "roms/<système>/";
        // Neither its folder nor its first track said which console: cartridges and floppies tell by their extension.
        if emu_library::ARCHIVE_EXTENSIONS.contains(&ext.as_str()) {
            format!("{any} (un CD : roms/megacd/, roms/psx/ ou roms/3do/)")
        } else {
            any.to_owned()
        }
    } else {
        ids.join(" ou ")
    };
    format!("{} : rangez ce fichier dans {advice}", path.display())
}

/// Title of a launch without content: « Bureau Atari ST », « Amstrad CPC (BASIC) » for the 8-bit computers.
pub fn desktop_title(system_id: &str, system: &str) -> String {
    match system_id {
        "cpc" | "c64" => format!("{system} (BASIC)"),
        _ => format!("Bureau {system}"),
    }
}

pub fn desktop_needs_core(core: &str) -> String {
    format!("Le core {core} n'est pas installé : l'installer depuis l'écran « Cores ».")
}

// ---- BIOS manquant, générique (design v6.0 §2.1 ; repris du dialogue Mega CD de la 2.1) ----------------

pub const FIRMWARE_RETRY: &str = "Réessayer";
pub const COPY_PATH: &str = "Copier le chemin";
pub const PATH_COPIED: &str = "Chemin copié dans le presse-papiers.";
pub const FIRMWARE_NO_DOWNLOAD: &str = "emu-rust ne télécharge jamais de BIOS commercial.";
pub const FIRMWARE_STILL_MISSING: &str = "Rien de nouveau : vérifiez le nom exact et le dossier.";

/// Region of a game, as in « un jeu Europe ».
pub fn region_name(region: emu_library::DiscRegion) -> &'static str {
    match region {
        emu_library::DiscRegion::Europe => "Europe",
        emu_library::DiscRegion::Usa => "USA",
        emu_library::DiscRegion::Japan => "Japon",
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
    wanted: &str,
    system: Option<&str>,
    region: Option<&str>,
    any_of: bool,
) -> String {
    let wanted = clean(wanted);
    match (any_of, system, region) {
        (true, Some(system), _) => format!("BIOS manquant ({})", clean(system)),
        (true, None, _) => "BIOS manquant".to_owned(),
        (false, Some(system), Some(region)) => {
            format!("BIOS manquant : {wanted} ({}, {region})", clean(system))
        }
        (false, Some(system), None) => format!("BIOS manquant : {wanted} ({})", clean(system)),
        (false, None, Some(region)) => format!("BIOS manquant : {wanted} ({region})"),
        (false, None, None) => format!("BIOS manquant : {wanted}"),
    }
}

/// Dialog body: the exact name (or every name of the table when the region is unknown), the other files present.
pub fn firmware_missing_body(
    game: &str,
    region: Option<&str>,
    wanted: &str,
    alternatives: &[String],
    others_present: &[String],
) -> String {
    let game = clean(game);
    let wanted = clean(wanted);
    let then =
        "puis choisissez « Réessayer » (ou « Importer un BIOS… » pour le choisir et le vérifier).";
    let mut s = if !alternatives.is_empty() {
        format!(
            "La région de « {game} » n'a pas pu être lue. Copiez votre BIOS dans le dossier ci-dessous, sous \
             l'un des noms exacts {} (majuscules et minuscules comprises), {then}",
            or_list(alternatives)
        )
    } else if let Some(region) = region {
        format!(
            "« {game} » est un jeu {region}. Copiez votre BIOS dans le dossier ci-dessous, sous le nom exact \
             {wanted} (majuscules et minuscules comprises), {then}"
        )
    } else {
        format!(
            "« {game} » a besoin du fichier {wanted}. Copiez-le dans le dossier ci-dessous, sous ce nom exact \
             (majuscules et minuscules comprises), {then}"
        )
    };
    if let (Some(region), false) = (region, others_present.is_empty()) {
        let verb = if others_present.len() == 1 {
            "est présent"
        } else {
            "sont présents"
        };
        let others: Vec<String> = others_present.iter().map(|o| clean(o)).collect();
        s.push_str(&format!(
            "\n{} {verb}, mais ce jeu est {region}.",
            others.join(", ")
        ));
    }
    s
}

/// « a, b ou c ».
fn or_list(items: &[String]) -> String {
    match items.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} ou {last}", rest.join(", ")),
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
    "For a controller that is not recognized, or set up wrong: you are asked for one button at a time.",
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

pub const PREPARE_TITLE: &str = "Préparation du jeu…";
pub const PREPARE_READING: &str = "Lecture de l'archive…";
pub const PREPARE_WAITS_SCAN: &str =
    "Un scan est en cours : l'extraction commence dès qu'il laisse la place.";
pub const PREPARE_CANCELLING: &str = "Annulation en cours…";
pub const PREPARE_NOTE: &str =
    "L'archive n'est jamais modifiée ; les sauvegardes sont gardées comme pour un .zip.";
pub const PREPARE_CANCELLED: &str = "Préparation du jeu annulée.";
pub const PREPARE_BUSY: &str = "Un jeu est déjà en préparation.";
pub const PREPARE_DURING_TIDY: &str = "tâche en cours : les ROMs sont en train d'être rangées. Relancez ce jeu à la \
                                       fin du rangement.";
pub const PREPARE_STOPPED: &str = "la préparation s'est arrêtée sans résultat (voir le Journal).";
pub const PREPARE_EXIT_UNFINISHED: &str = "extraction encore en cours à la fermeture : ses fichiers temporaires seront \
                                           supprimés à un prochain démarrage";

/// Confirmation of a working copy that cannot be locked (design v8.1 §3.2).
pub const UNPROTECTED_TITLE: &str = "Copie de travail non protégée";
pub const UNPROTECTED_ANYWAY: &str = "Jouer quand même";
pub const UNPROTECTED_NO_STATES: &str =
    "Les sauvegardes d'état ne seront pas disponibles pendant cette partie.";
pub const UNPROTECTED_SAVED_KEPT: &str =
    "Les disquettes déjà enregistrées sont gardées, mais cette partie ne les utilisera pas.";

pub fn unprotected_body(game: &str) -> String {
    format!(
        "emu-rust ne peut pas protéger la copie de travail de « {} ». Vous pouvez jouer quand même, mais ce que le jeu \
         écrira sur ses disquettes sera perdu en quittant.",
        clean(game)
    )
}

/// A DOS game in a `.7z`: converted once, then reused.
pub fn prepare_dos_body(game: &str) -> String {
    format!(
        "Préparation de « {} » : l'archive est convertie au premier lancement, puis réutilisée.",
        clean(game)
    )
}

pub fn prepare_body(game: &str) -> String {
    format!("Extraction de « {} » avant le lancement.", clean(game))
}

/// Above [`PREPARE_READING`]: the CD may be in the cache already, nothing is extracted yet.
pub fn finding_body(game: &str) -> String {
    format!("Jeu : « {} ».", clean(game))
}

/// The question before the CD of an archive is extracted (design v8.1 §9.3.10).
pub const DISC_TITLE: &str = "CD dans une archive";
pub const DISC_EXTRACT: &str = "Extraire";
pub const DISC_NOTE: &str = "L'archive n'est jamais modifiée.";
pub const DISC_CANCELLED: &str = "Extraction annulée. Vous pouvez aussi décompresser l'archive vous-même, puis relancer un scan.";

pub fn disc_question(game: &str, bytes: u64) -> String {
    format!(
        "« {} » est un CD dans une archive. Pour y jouer, emu-rust l'extrait dans son cache ({}). La première fois peut \
         être longue ; ensuite, le CD est réutilisé.",
        clean(game),
        archive_cache_size(Lang::default(), bytes.div_ceil(1_000_000))
    )
}

pub fn disc_will_be_over_limit(total: u64, limit: u64) -> String {
    format!(
        "Le cache dépassera sa limite de {} ({} en tout) : les autres copies sont à garder.",
        archive_cache_size(Lang::default(), limit.div_ceil(1_000_000)),
        archive_cache_size(Lang::default(), total.div_ceil(1_000_000))
    )
}

/// The same, once the CD is extracted.
pub fn disc_over_limit(total: u64, limit: u64) -> String {
    format!(
        "Le cache dépasse sa limite de {} ({} en tout) : les autres copies sont à garder. Vous pouvez l'augmenter dans \
         les Réglages.",
        archive_cache_size(Lang::default(), limit.div_ceil(1_000_000)),
        archive_cache_size(Lang::default(), total.div_ceil(1_000_000))
    )
}

// ---- Extracted CDs, in the settings (design v8.1 §9.3.10) --------------------------------------------------------

pub const DISCS_MEASURING: &str = "CD extraits : calcul…";
pub const DISCS_CLEAR: &str = "Supprimer les CD extraits";
pub const DISCS_CLEAR_YES: &str = "Supprimer";
pub const DISCS_CLEARING: &str = "Suppression des CD extraits…";
pub const DISCS_NONE: &str = "Aucun CD extrait à supprimer.";
pub const DISCS_CLEAR_STOPPED: &str =
    "La suppression des CD extraits s'est arrêtée sans résultat (voir le Journal).";

pub fn discs_extracted(discs: u32, bytes: u64) -> String {
    format!("CD extraits : {discs} ({})", disc_space(bytes))
}

pub fn discs_clear_question(discs: u32, bytes: u64) -> String {
    let what = match discs {
        0 => "les restes d'extraction".to_owned(),
        1 => "1 CD extrait".to_owned(),
        n => format!("{n} CD extraits"),
    };
    format!(
        "Supprimer {what} et libérer jusqu'à {} ? Vos archives et vos sauvegardes ne sont pas touchées ; un CD supprimé est \
         extrait de nouveau quand vous y rejouez.",
        disc_space(bytes)
    )
}

/// `in_use`: busy, here or elsewhere. `kept`: the user added a file to their folder.
pub fn discs_cleared(removed: u32, freed: u64, in_use: u32, kept: u32) -> String {
    let mut done = match (removed, freed) {
        (0, 0) => "Aucun CD supprimé.".to_owned(),
        (0, _) => format!("{} libérés.", disc_space(freed)),
        (1, _) => format!("1 CD supprimé, {} libérés.", disc_space(freed)),
        (n, _) => format!("{n} CD supprimés, {} libérés.", disc_space(freed)),
    };
    for (discs, why) in [
        (in_use, "partie en cours ou CD occupé"),
        (kept, "le dossier contient un fichier que vous avez ajouté"),
    ] {
        if discs > 0 {
            let s = if discs > 1 { "s" } else { "" };
            done.push_str(&format!(" {discs} CD gardé{s} : {why}."));
        }
    }
    done
}

pub fn discs_clear_failed(e: &str) -> String {
    format!(
        "Les CD extraits n'ont pas tous été supprimés : {}",
        clean(e)
    )
}

/// In the unit of the setting of the cache, or thousands of it: « 1,4 Go ».
fn disc_space(bytes: u64) -> String {
    const GB: u64 = 1_000_000_000;
    if bytes < GB {
        return archive_cache_size(Lang::default(), bytes.div_ceil(1_000_000));
    }
    let tenths = bytes / (GB / 10);
    format!("{},{} Go", tenths / 10, tenths % 10)
}

// ---- PC-DOS (design v4.0) ---------------------------------------------------------------------------------

pub const DOS_FOLDER_HINT: &str = "P : lancer un autre programme de ce jeu";
pub const DOS_SNAPSHOT_TITLE: &str = "Préparation du jeu…";
pub const DOS_SNAPSHOT_NOTE: &str = "Une copie du dossier est rangée dans le cache (vos fichiers ne sont jamais \
                                     modifiés) ; elle est refaite seulement si le dossier change.";
pub const DOS_SNAPSHOT_CANCELLED: &str = "Préparation du jeu annulée.";
pub const DOS_BUSY: &str = "Un jeu DOS est déjà en préparation.";
pub const DOS_NO_PROGRAM: &str = "Aucun programme (.exe, .com, .bat) à la racine de ce dossier.";
pub const DOS_PROGRAMS_TITLE: &str = "Lancer un autre programme…";
pub const DOS_PROGRAMS_HINT: &str = "Flèches / Tab : choisir · Entrée : valider · Échap : retour. Les programmes \
                                     des sous-dossiers et des images se lancent depuis le menu DOS.";
pub const DOS_ONCE: &str = "Pour cette fois";
pub const DOS_BY_DEFAULT: &str = "Par défaut (à chaque lancement)";
pub const DOS_AUTOBOOT_WINS: &str = "Un programme a été choisi dans le menu DOS (touche Droite) : il reste lancé par défaut. \
                                     Utilisez « Changer de programme de démarrage » dans le menu du jeu.";
pub const DOS_CLEAR_DEFAULT: &str = "Revenir au menu DOS";
pub const DOS_DEFAULT_CLEARED: &str = "Programme par défaut retiré : le menu DOS choisira.";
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

pub const DOS_CACHE_SECTION: &str = "Jeux DOS";
pub const DOS_CACHE_NOTE: &str = "Copies des jeux en dossier et des jeux tirés d'un .7z : supprimées, puis \
                                  refaites au besoin. Vos sauvegardes ne sont pas touchées.";
pub const DOS_CACHE_CLEARED: &str = "Cache DOS vidé.";

pub fn dos_snapshot_body(game: &str) -> String {
    format!("Copie de « {game} » dans le cache avant le premier lancement.")
}

pub fn dos_default_program(program: &str) -> String {
    format!("Programme par défaut : {program}")
}

pub fn dos_cache_button(size: Option<u64>) -> String {
    match size {
        Some(s) => format!(
            "Vider le cache DOS ({})",
            crate::ui::text::format_size(Lang::Fr, s)
        ),
        None => "Vider le cache DOS (calcul…)".to_owned(),
    }
}

/// `in_use`: copies kept because another window plays their game.
pub fn dos_cache_cleared(in_use: u64) -> String {
    match in_use {
        0 => DOS_CACHE_CLEARED.to_owned(),
        1 => format!("{DOS_CACHE_CLEARED} 1 copie gardée : utilisée par une autre fenêtre."),
        n => format!("{DOS_CACHE_CLEARED} {n} copies gardées : utilisées par une autre fenêtre."),
    }
}

pub fn dos_cache_failed(e: &str) -> String {
    format!("Cache DOS non vidé : {e}")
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

pub const CD32X_TITLE: &str = "CD 32X";
pub const CD32X_MENU_ON: &str = "Ce jeu est un CD 32X";
pub const CD32X_MENU_OFF: &str = "Ce n'est pas un CD 32X";
/// Help line when the selected game may be a CD 32X (unknown content, e.g. every `.chd`).
pub const CD32X_INVITE: &str = "Jeu Sega CD 32X ? Clic droit > Ce jeu est un CD 32X (ou touche X)";
/// Help line of a game that can be marked by hand.
pub const CD32X_KEY_ON: &str = "X : ce jeu est un CD 32X";
/// Help line of a game marked by hand.
pub const CD32X_KEY_OFF: &str = "X : ce n'est pas un CD 32X";

pub fn cd32x_save_failed(game: &str, e: &str) -> String {
    format!(
        "Marque CD 32X de « {} » annulée, réglages non enregistrés : {}",
        clean(game),
        clean(e)
    )
}

pub const CD32X_FILE_CHANGED: &str = "son fichier a changé depuis le dernier scan.";

/// The mark read on the disc itself; the game is launched with picodrive all the same.
pub fn cd32x_not_stored(game: &str, e: &str) -> String {
    format!(
        "Marque CD 32X de « {} » non enregistrée : {}",
        clean(game),
        clean(e)
    )
}

/// After marking: the core change, the saves not carried over, same-name games, other discs (ADR 0024 §2, §4).
pub fn cd32x_marked(game: &str, same_name: usize) -> String {
    let mut msg = format!(
        "« {} » sera lancé avec le core picodrive, et non plus avec celui du Mega CD. Ses sauvegardes faites avec \
         genesis_plus_gx (.brm) ne sont pas reprises.",
        clean(game)
    );
    if same_name > 1 {
        msg.push_str(&format!(
            " {same_name} jeux Mega CD portent ce nom de fichier : tous seront lancés avec picodrive."
        ));
    }
    msg.push_str(" Si le jeu a d'autres disques listés à part, marquez-les aussi.");
    msg
}

pub fn cd32x_unmarked(game: &str, same_name: usize) -> String {
    let mut msg = format!(
        "« {} » n'est plus marqué CD 32X : il sera lancé avec le core habituel du Mega CD.",
        clean(game)
    );
    if same_name > 1 {
        msg.push_str(&format!(
            " {same_name} jeux Mega CD portent ce nom de fichier : tous perdent la marque."
        ));
    }
    msg
}

// ---- Systèmes non testés : lancement (ADR 0025 §5, §6, §7) ------------------------------------------------

pub const CUSTOM_ACCEPT_TITLE: &str = "Contenu non vérifié";
pub const CUSTOM_ACCEPT_YES: &str = "Accepter et continuer";
pub const CUSTOM_UNTESTED_TITLE: &str = "Système non testé";
pub const CUSTOM_TRY_AND_LAUNCH: &str = "Essayer puis lancer";
pub const CUSTOM_LAUNCH: &str = "Lancer";
pub const CUSTOM_WORKS_FOR_ME: &str = "Ça marche chez moi";
pub const CUSTOM_TRY_TITLE: &str = "Essai du jeu";
pub const CUSTOM_TRY_NOTE: &str =
    "L'essai vérifie le démarrage seulement. Vos fichiers ne sont pas touchés.";
pub const CUSTOM_TRY_CANCELLED: &str = "Essai annulé : le jeu n'est pas lancé.";
pub const CUSTOM_FAILED_TITLE: &str = "L'essai du jeu a échoué";
pub const CUSTOM_CHANGE_CORE: &str = "Changer de core";
pub const CUSTOM_CHANGE_CORE_HINT: &str =
    "Choisissez un autre core pour ce système dans « Core utilisé », puis relancez le jeu.";
pub const CRASH_NOTICE_TITLE: &str = "Arrêt inattendu";
pub const CUSTOM_BUSY: &str = "Un essai de jeu est déjà en cours.";

pub fn custom_accept_body(core: &str) -> String {
    format!(
        "Le core « {} » n'a pas été examiné : il peut contenir des fichiers dont emu-rust ne connaît pas l'origine. \
         L'utiliser quand même ?",
        clean(core)
    )
}

pub fn custom_untested_body(game: &str, system: &str, core: &str) -> String {
    format!(
        "« {} » est un jeu d'un système non testé ({}, core {}). Rien ne garantit qu'il démarre ni que ses \
         sauvegardes fonctionnent.",
        clean(game),
        clean(system),
        clean(core)
    )
}

pub fn custom_try_body(game: &str) -> String {
    format!(
        "Essai de « {} » en cours (30 secondes au plus)…",
        clean(game)
    )
}

/// Why no dry run was made: the launch goes on after the warning only.
pub fn custom_not_tried(why: &str) -> String {
    format!("Pas d'essai : {why}.")
}

pub const NOT_TRIED_ARCHIVE: &str = "le jeu est dans une archive";
pub const NOT_TRIED_SEVERAL_FILES: &str = "le jeu tient en plusieurs fichiers";
pub const NOT_TRIED_TOO_BIG: &str = "le jeu est trop gros pour être copié";
pub const NOT_TRIED_FAILED: &str = "l'essai n'a pas pu être préparé";

pub fn custom_failed_crashed(code: Option<i32>) -> String {
    match code {
        Some(code) => format!("Le core s'est arrêté pendant l'essai (code {code})."),
        None => "Le core s'est arrêté brutalement pendant l'essai.".to_owned(),
    }
}

pub const CUSTOM_FAILED_TIMEOUT: &str = "Le core n'a pas fini l'essai en 30 secondes.";

pub fn custom_failed_load(message: &str) -> String {
    format!("Le core n'a pas pu charger le jeu : {}", clean(message))
}

pub fn crash_notice(game: &str, core: &str, untested: bool) -> String {
    let base = format!(
        "emu-rust s'est arrêté pendant « {} » avec {} : plantage, arrêt forcé ou coupure.",
        clean(game),
        clean(core)
    );
    if untested {
        format!("{base} Ce core n'est pas testé pour ce système : essayez-en un autre.")
    } else {
        base
    }
}

// ---- Systèmes non testés : Réglages (ADR 0025 §2, §9, §10) -----------------------------------------------

pub const CUSTOM_SYSTEMS_TITLE: &str = "Systèmes non testés";
pub const CUSTOM_SYSTEMS_NOTE: &str = "Systèmes ajoutés depuis l'écran Cores (« Ajouter un système non testé… »). \
     Leurs jeux vont dans le dossier roms/<identifiant>/ ; emu-rust ne garantit pas qu'ils fonctionnent.";
pub const CUSTOM_SYSTEMS_NONE: &str = "Aucun système ajouté.";
pub const CUSTOM_EDIT: &str = "Modifier";
pub const CUSTOM_DELETE: &str = "Supprimer";
pub const CUSTOM_OPEN_FOLDER: &str = "Ouvrir le dossier des définitions";
pub const CUSTOM_PROBLEMS_TITLE: &str = "Systèmes en erreur";
pub const CUSTOM_RETIRED_TITLE: &str = "Systèmes retirés";
pub const CUSTOM_RESTORE: &str = "Restaurer";
pub const CUSTOM_FORGET: &str = "Oublier ses jeux";
pub const EDIT_DEFINITION_GONE: &str =
    "Ce système a été supprimé entre-temps : rien n'est enregistré. Fermez le formulaire.";
pub const CUSTOM_WAITING_PUBLICATION: &str =
    "Le changement s'appliquera à la fin du scan ou du rangement en cours.";
pub const CUSTOM_BUSY_TASK: &str = "Impossible pendant un scan, un rangement, la préparation d'un jeu ou une mise à jour des DAT : réessayez à la fin.";
pub const CUSTOM_NO_LIBRARY: &str =
    "La bibliothèque est indisponible : réessayez après un redémarrage.";

pub fn custom_system_line(name: &str, id: &str, cores: &[String]) -> String {
    format!(
        "{} (roms/{}/) : {}",
        clean(name),
        clean(id),
        clean_list(cores)
    )
}

/// One refused or unreadable definition.
pub fn definition_problem(file: &str, error: &str) -> String {
    format!("{} : {}", clean(file), clean(error))
}

/// The single line that stands for every definition beyond the bound.
pub fn too_many_definitions(count: usize, bound: usize) -> String {
    let word = if count > 1 {
        "définitions ignorées"
    } else {
        "définition ignorée"
    };
    format!("{count} {word} au-delà de {bound}")
}

pub const TOO_MANY_HINT: &str =
    "Retirez des définitions du dossier pour que les suivantes soient lues.";
pub const TOO_MANY_LIST: &str = "Fichiers ignorés";

pub fn retired_removed_line(id: &str) -> String {
    format!("{} : retiré par vous", clean(id))
}

pub fn retired_replaced_line(id: &str, official: Option<&str>) -> String {
    match official {
        Some(name) => format!("{} : remplacé par {}", clean(id), clean(name)),
        None => format!("{} : remplacé par un système officiel", clean(id)),
    }
}

pub const RETIRED_REPLACED_NOTE: &str =
    "Seule l'annulation du rangement qui a fait la bascule le rend.";

pub fn custom_switch_open(id: &str) -> String {
    format!(
        "Une bascule de « {} » vers un système officiel est en cours ou à terminer : terminez-la d'abord.",
        clean(id)
    )
}

pub fn custom_switch_unreadable(error: &str) -> String {
    format!(
        "Le journal des rangements n'a pas pu être lu ({}) : le système n'est pas modifié.",
        clean(error)
    )
}

pub fn custom_write_failed(error: &str) -> String {
    format!(
        "La définition n'a pas pu être écrite : {}. Vérifiez le dossier des définitions et réessayez.",
        clean(error)
    )
}

pub const CONFIRM_DELETE_TITLE: &str = "Supprimer le système";
pub const CONFIRM_DELETE_YES: &str = "Supprimer";
pub const CONFIRM_CANCEL: &str = "Annuler";

pub fn confirm_delete_body(name: &str) -> String {
    format!(
        "Supprimer « {} » ? Ses fichiers et ses sauvegardes ne sont pas touchés ; ses jeux restent dans la \
         bibliothèque, masqués. « Restaurer » (Systèmes retirés) les fait revenir.",
        clean(name)
    )
}

pub const CONFIRM_UNCERTAIN_TITLE: &str = "Supprimer un système au même identifiant qu'un officiel";
pub const CONFIRM_UNCERTAIN_YES: &str = "Oublier ses jeux et supprimer";

pub fn confirm_uncertain_body(name: &str, official: &str) -> String {
    format!(
        "« {} » a le même identifiant que le système officiel « {} » : ses jeux apparaîtraient sous ce système. \
         La suppression oublie donc ses jeux dans la bibliothèque (vos fichiers ne sont pas touchés ; les \
         jeux du système officiel sont gardés).",
        clean(name),
        clean(official)
    )
}

pub const UNCERTAIN_GAMES_TITLE: &str = "Des jeux sont encore dans le dossier";

pub fn uncertain_games_body(id: &str, files: &[String], more: bool) -> String {
    let mut list = files
        .iter()
        .map(|f| clean(f))
        .collect::<Vec<_>>()
        .join("\n");
    if more {
        list.push_str("\n…");
    }
    format!(
        "Déplacez ces fichiers hors de roms/{}/ (ou supprimez-les), puis recommencez. Une archive qui ne peut pas être \
         lue est comptée comme un jeu.\n{list}",
        clean(id)
    )
}

pub const OPEN_GAMES_FOLDER: &str = "Ouvrir le dossier";
pub const CONFIRM_FORGET_TITLE: &str = "Oublier les jeux du système";

/// `frozen_only`: a system with this id is active, so only the games it does not recognize are forgotten.
pub fn confirm_forget_body(id: &str, frozen_only: bool) -> String {
    if frozen_only {
        return format!(
            "Un système actif porte le même identifiant que « {} » : seuls les jeux qu'il ne reconnaît pas (gardés, \
             masqués) sont oubliés dans la bibliothèque, favoris, historique et jaquettes compris ; ses propres jeux \
             ne sont pas touchés. Vos fichiers ne sont pas touchés. Cette action est définitive.",
            clean(id)
        );
    }
    format!(
        "Oublier tous les jeux de « {} » dans la bibliothèque (favoris, historique et jaquettes compris) ? \
         Vos fichiers ne sont pas touchés. Cette action est définitive.",
        clean(id)
    )
}

pub const CONFIRM_FORGET_YES: &str = "Oublier ses jeux";

pub fn custom_deleted(name: &str) -> String {
    format!(
        "Système « {} » supprimé : ses jeux sont masqués.",
        clean(name)
    )
}

pub fn custom_restored(id: &str) -> String {
    format!("Système « {} » restauré.", clean(id))
}

pub fn custom_forgotten(id: &str) -> String {
    format!("Jeux de « {} » oubliés.", clean(id))
}

pub fn custom_saved(name: &str) -> String {
    format!("Système « {} » enregistré.", clean(name))
}

pub const EDIT_TITLE: &str = "Modifier le système";
pub const EDIT_NAME: &str = "Nom";
pub const EDIT_EXTENSIONS: &str = "Extensions (séparées par des virgules)";
pub const EDIT_SCREENSCRAPER: &str = "Numéro ScreenScraper";
pub const EDIT_IGDB: &str = "Numéro IGDB";
pub const EDIT_CORES: &str = "Cores (le premier est utilisé)";
pub const EDIT_FIRMWARE: &str = "Ne plus avertir pour ces fichiers système";
pub const EDIT_SAVE: &str = "Enregistrer";
pub const EDIT_CANCEL: &str = "Annuler";
pub const EDIT_RECALC: &str = "Recalculer depuis le core";
pub const EDIT_SEARCH_DAT: &str = "Chercher la base d'identification";
pub const EDIT_UP: &str = "Monter";
pub const EDIT_DOWN: &str = "Descendre";
pub const EDIT_REMOVE_CORE: &str = "Retirer";
pub const EDIT_NO_DATABASE: &str =
    "Ce système n'a pas de nom de base libretro : aucune base ni jaquette n'est cherchée en ligne.";
pub const EDIT_NUMBER_INVALID: &str = "Un numéro doit être un entier positif (ou vide).";
pub const EDIT_NO_CORE: &str = "Gardez au moins un core.";

pub fn edit_validation(error: &str) -> String {
    format!("Définition refusée : {}.", clean(error))
}

pub const TASK_INTERRUPTED: &str = "tâche interrompue";
pub const RECALC_RUNNING: &str = "Lecture du core en cours…";
pub const SEARCH_RUNNING: &str = "Recherche de la base en cours…";

pub fn recalc_done(name: &str, extensions: &[String]) -> String {
    format!(
        "« {} » : extensions relues dans le core ({}). Enregistrez pour les garder.",
        clean(name),
        clean_list(extensions)
    )
}

pub const RECALC_NEEDS_CORE: &str =
    "Le core n'est pas installé : installez-le depuis l'écran Cores, puis recalculez.";

pub fn recalc_failed(why: &str) -> String {
    format!("Le core n'a pas pu être lu : {}", clean(why))
}

pub fn search_found(sources: &[&str]) -> String {
    format!(
        "Base trouvée ({}). La définition est enregistrée avec ce que vous avez saisi, puis la base est importée.",
        sources.join(", ")
    )
}

pub const SEARCH_IMPORT_LATER: &str = "Une mise à jour des DAT est en cours : la base trouvée sera importée à la prochaine mise à jour.";

pub const SEARCH_NOT_FOUND: &str = "Aucune base d'identification trouvée pour ce nom.";

pub fn search_failed(why: &str) -> String {
    format!(
        "La recherche a échoué : {}. Vérifiez la connexion et réessayez.",
        clean(why)
    )
}

// ---- Systèmes non testés : ajout terminé ------------------------------------------------------------------

pub const ADDED_TITLE: &str = "Système ajouté";
pub const ADDED_OK: &str = "OK";

pub fn added_body(names: &[String], ids: &[String], existing: &[String]) -> String {
    let folders = ids
        .iter()
        .map(|id| format!("roms/{}/", clean(id)))
        .collect::<Vec<_>>()
        .join(", ");
    let mut body = format!(
        "{} : ajouté. Déposez vos jeux dans {folders}. Ce système n'est pas testé : un avertissement s'affiche \
         au premier lancement de chaque jeu.",
        clean_list(names)
    );
    if !existing.is_empty() {
        let list = existing
            .iter()
            .map(|id| format!("roms/{}/", clean(id)))
            .collect::<Vec<_>>()
            .join(", ");
        body.push_str(&format!(
            " Le dossier {list} existait déjà : ses fichiers sont pris en compte au scan."
        ));
    }
    body
}

pub fn add_failed(error: &str) -> String {
    format!(
        "Le système n'a pas pu être ajouté : {}. Vérifiez le dossier des définitions et réessayez.",
        clean(error)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_done_mentions_cautious_scan_only_when_set() {
        let mut r = ScanReport::default();
        assert!(!scan_done(&r).contains(SCAN_CAUTIOUS));
        r.cautious = true;
        assert!(scan_done(&r).contains(SCAN_CAUTIOUS));
    }

    #[test]
    fn scan_done_mentions_marker_failure_only_when_set() {
        let mut r = ScanReport::default();
        assert!(!scan_done(&r).contains(SCAN_MARKER_FAILED));
        r.marker_failed = true;
        assert!(scan_done(&r).contains(SCAN_MARKER_FAILED));
    }

    #[test]
    fn an_unclassified_archive_may_be_a_cd() {
        for name in ["Dune.zip", "Dune.7Z"] {
            assert_eq!(
                unclassified_line(Path::new(name)),
                format!(
                    "{name} : rangez ce fichier dans roms/<système>/ (un CD : roms/megacd/, roms/psx/ ou roms/3do/)"
                )
            );
        }
        let other = unclassified_line(Path::new("Dune.zzz"));
        assert!(other.ends_with("dans roms/<système>/"), "{other}");
    }

    #[test]
    fn extracted_cds_are_counted_in_the_unit_of_the_cache() {
        assert_eq!(discs_extracted(0, 0), "CD extraits : 0 (0 Mo)");
        assert_eq!(discs_extracted(1, 999_999_999), "CD extraits : 1 (1000 Mo)");
        assert_eq!(
            discs_extracted(3, 1_449_000_000),
            "CD extraits : 3 (1,4 Go)"
        );
        assert_eq!(discs_cleared(0, 0, 0, 0), "Aucun CD supprimé.");
        assert_eq!(discs_cleared(0, 5_000_000, 0, 0), "5 Mo libérés.");
        assert_eq!(
            discs_cleared(1, 5_000_000, 2, 1),
            "1 CD supprimé, 5 Mo libérés. 2 CD gardés : partie en cours ou CD occupé. 1 CD gardé : le dossier contient \
             un fichier que vous avez ajouté."
        );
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
            assert!(!hint.is_empty());
        }
        assert!(empty_hint(Path::new("/x/roms")).contains("scan"));
        assert!(EMPTY_FAVORITES_HINT.contains('F'));
        assert!(EMPTY_NO_FILES_HINT.contains("rescann"));
        assert!(NO_MATCH_CLEAR.contains("filtre"));
    }

    #[test]
    fn error_messages_carry_an_action() {
        let acts = ["Vérifiez", "Relancez", "réessayez", "rescannez"];
        for msg in [
            scan_failed("x"),
            dat_failed(Lang::Fr, "x"),
            launch_failed("Jeu", "x"),
            DB_UNAVAILABLE.to_owned(),
        ] {
            assert!(acts.iter().any(|a| msg.contains(a)), "{msg}");
        }
    }
}
