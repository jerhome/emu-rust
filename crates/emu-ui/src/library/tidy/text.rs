//! User-facing strings of « Ranger les ROMs… » (ADR 0023 §4), in one place for a future translation.

use std::path::{Path, PathBuf};

use emu_library::{TidyBlock, TidyReason};

use crate::lang::{Lang, Tr, plural, tr};

fn clean(s: &str) -> String {
    crate::ui::text::sanitize_core_text(s)
}

/// Paths of the user's files: shown with `/`, sanitized (file names are untrusted text).
pub fn path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    // Windows verbatim prefix (`\\?\C:\…`): noise for the reader.
    clean(s.strip_prefix("//?/").unwrap_or(&s))
}

/// `roms/<p>` for a path relative to the roms root; `roms` for the root itself (`.` or empty).
pub fn root_path(l: Lang, p: &Path) -> String {
    let p = path(p);
    if p.is_empty() || p == "." {
        tr!(l, "le dossier roms", "the roms folder")
    } else {
        format!("roms/{p}")
    }
}

pub const CREATE_FOLDERS: Tr = Tr::new(
    "Créer les dossiers des systèmes",
    "Create the system folders",
);
pub const OPEN_TIDY: Tr = Tr::new("Ranger les ROMs…", "Organize ROMs…");
pub const TIDY_SETTINGS_NOTE: Tr = Tr::new(
    "Range le dossier des ROMs d'emu-rust (pas les autres dossiers) : un aperçu \
     est montré, rien n'est déplacé sans votre accord.",
    "Organizes the ROM folder of emu-rust (not the other folders): a preview is shown, nothing is \
         moved without your approval.",
);

pub fn folders_created(l: Lang, n: usize) -> String {
    match n {
        0 => tr!(
            l,
            "Tous les dossiers des systèmes existent déjà.",
            "All the system folders already exist."
        ),
        1 => tr!(l, "1 dossier de système créé.", "1 system folder created."),
        n => tr!(
            l,
            "{n} dossiers de systèmes créés.",
            "{n} system folders created."
        ),
    }
}

pub fn folders_failed(l: Lang, e: &str) -> String {
    tr!(l, "Dossiers non créés : {e}", "Folders not created: {e}")
}

pub const TITLE: Tr = Tr::new("Ranger les ROMs", "Organize ROMs");
pub const BACK: Tr = Tr::new("Retour", "Back");
pub const CLOSE_WITHOUT_TIDY: Tr = Tr::new("Fermer sans ranger", "Close without organizing");
pub const STOP: Tr = Tr::new("Arrêter l'analyse", "Stop the analysis");
pub const RETRY: Tr = Tr::new("Analyser de nouveau", "Analyze again");
pub fn apply(l: Lang, units: usize) -> String {
    let s = plural(l, units as u64);
    tr!(l, "Ranger {units} jeu(x)", "Organize {units} game{s}")
}
pub const INTRO: Tr = Tr::new(
    "Aperçu : rien n'a encore été déplacé. Les fichiers sont déplacés sans jamais être renommés, \
         écrasés ni supprimés ; un jeu déjà dans la bibliothèque garde ses favoris, sauvegardes et \
         jaquettes.",
    "Preview: nothing has been moved yet. Files are moved without ever being renamed, overwritten or \
         deleted; a game already in the library keeps its favorites, saves and covers.",
);
pub const SECOND_INSTANCE: Tr = Tr::new(
    "Fermez toute autre fenêtre d'emu-rust avant de ranger.",
    "Close any other emu-rust window before organizing.",
);
pub const HINT: Tr = Tr::new(
    "Tab : élément suivant · Espace / Entrée : cocher ou choisir · Échap : retour",
    "Tab: next item · Space / Enter: check or choose · Esc: back",
);

pub const REFUSED_SCAN: Tr = Tr::new(
    "Rangement impossible pendant un scan : attendez la fin du scan.",
    "Cannot organize during a scan: wait for the scan to end.",
);
pub const REFUSED_DOWNLOAD: Tr = Tr::new(
    "Rangement impossible pendant un téléchargement : attendez qu'il se termine.",
    "Cannot organize during a download: wait for it to end.",
);
pub const REFUSED_EXTRACTION: Tr = Tr::new(
    "Rangement impossible, tâche en cours : un jeu est tiré de son archive. Attendez la fin.",
    "Cannot organize, task in progress: a game is being taken out of its archive. Wait for the end.",
);
pub const REFUSED_GAME: Tr = Tr::new(
    "Rangement impossible pendant une partie.",
    "Cannot organize during a game.",
);
pub const REFUSED_NO_DB: Tr = Tr::new(
    "Rangement impossible : la bibliothèque est indisponible.",
    "Cannot organize: the library is unavailable.",
);

pub fn analysing(l: Lang, files: u64) -> String {
    tr!(
        l,
        "Analyse du dossier des ROMs… {files} fichiers examinés",
        "Analyzing the ROM folder… {files} files examined"
    )
}

pub const ANALYSIS_STOPPED: Tr = Tr::new("Analyse arrêtée.", "Analysis stopped.");
pub const CHOICE_INTERRUPTED: Tr = Tr::new(
    "Choix non appliqué : la mise à jour de l'aperçu a été interrompue.",
    "Choice not applied: the update of the preview was interrupted.",
);

/// A system choice is being applied (collisions may need large files to be read).
pub fn updating(l: Lang, pending: usize) -> String {
    match pending {
        0 | 1 => tr!(l, "Mise à jour de l'aperçu…", "Updating the preview…"),
        n => tr!(
            l,
            "Mise à jour de l'aperçu… ({n} choix en cours)",
            "Updating the preview… ({n} choices pending)"
        ),
    }
}

pub fn no_roms_folder(l: Lang, p: &Path) -> String {
    tr!(
        l,
        "Aucun dossier de ROMs : {} n'existe pas encore. Créez-le (« Créer les dossiers des systèmes ») \
         et placez-y vos jeux.",
        "No ROM folder: {} does not exist yet. Create it (\"Create the system folders\") and put your games in it.",
        path(p)
    )
}

pub fn analysis_failed(l: Lang, e: &str) -> String {
    tr!(l, "Analyse impossible : {e}", "Cannot analyze: {e}")
}

pub const NOTHING_TO_DO: Tr = Tr::new(
    "Rien à ranger : tout est déjà dans le dossier de son système.",
    "Nothing to organize: everything is already in the folder of its system.",
);

pub fn summary(l: Lang, units: usize, files: usize, bytes: u64, dirs: usize) -> String {
    let [game, file, folder] = [units, files, dirs].map(|n| plural(l, n as u64));
    tr!(
        l,
        "Cochés : {units} jeu(x), {files} fichier(s), {} · {dirs} dossier(s) de destination",
        "Checked: {units} game{game}, {files} file{file}, {} · {dirs} destination folder{folder}",
        crate::ui::text::format_size(l, bytes)
    )
}

pub fn counts(l: Lang, already: u64, ignored: u64) -> String {
    tr!(
        l,
        "Déjà rangés : {already} · Ignorés (pas des jeux) : {ignored}",
        "Already organized: {already} · Ignored (not games): {ignored}"
    )
}

/// Folders of a retired or broken system (ADR 0025 §12): nothing is taken from them nor put in them.
pub fn reserved_folders(l: Lang, folders: &[String]) -> String {
    let list = folders
        .iter()
        .map(|f| format!("roms/{}/", clean(f)))
        .collect::<Vec<_>>()
        .join(", ");
    tr!(
        l,
        "Dossier d'un système retiré ou en erreur : laissé tel quel ({list}). Rien n'y est pris, rien n'y est posé.",
        "Folder of a system that was removed or has errors: left as is ({list}). Nothing is taken from \
         it, nothing is put in it."
    )
}

pub const GROUP_CHOOSE: Tr = Tr::new("Système à choisir", "System to choose");
pub const GROUP_LEFT: Tr = Tr::new("Laissés en place", "Left in place");

pub fn group_system(name: &str, id: &str, n: usize) -> String {
    format!("{} (roms/{id}/) — {n}", clean(name))
}

pub fn group_count(label: &str, n: usize) -> String {
    format!("{label} — {n}")
}

pub fn system_name(id: &str) -> String {
    emu_library::system(id).map_or_else(|| clean(id), |s| clean(&s.name))
}

pub fn destination(l: Lang, to: &Path) -> String {
    tr!(l, "vers roms/{}", "to roms/{}", path(to))
}

const REASON_LIBRARY: Tr = Tr::new("déjà dans la bibliothèque", "already in the library");
const REASON_HEADER: Tr = Tr::new("reconnu par son en-tête", "recognized by its header");
const REASON_DAT_HASH: Tr = Tr::new(
    "reconnu par son empreinte (DAT)",
    "recognized by its hash (DAT)",
);
const REASON_ARCHIVE: Tr = Tr::new(
    "d'après le contenu de l'archive",
    "from the content of the archive",
);
const REASON_DAT_EXACT: Tr = Tr::new(
    "reconnu par son nom exact (DAT)",
    "recognized by its exact name (DAT)",
);
const REASON_DAT_NAME: Tr = Tr::new(
    "d'après son nom (DAT) : à vérifier",
    "from its name (DAT): to be checked",
);
const REASON_EXTENSION: Tr = Tr::new("d'après son extension", "from its extension");
const REASON_DOS_FOLDER: Tr = Tr::new(
    "dossier avec un programme : jeu DOS probable, à vérifier",
    "folder with a program: probably a DOS game, to be checked",
);

/// `sure`: nothing is left for the user to check.
pub fn reason(l: Lang, r: TidyReason, sure: bool) -> &'static str {
    match r {
        TidyReason::Library => REASON_LIBRARY,
        TidyReason::Header => REASON_HEADER,
        TidyReason::DatHash => REASON_DAT_HASH,
        TidyReason::ArchiveContent => REASON_ARCHIVE,
        TidyReason::DatName if sure => REASON_DAT_EXACT,
        TidyReason::DatName => REASON_DAT_NAME,
        TidyReason::Extension => REASON_EXTENSION,
        TidyReason::DosFolder => REASON_DOS_FOLDER,
    }
    .get(l)
}

pub const SURE: Tr = Tr::new("sûr", "sure");
pub const SUGGESTED: Tr = Tr::new("suggéré, décoché", "suggested, unchecked");
pub const AMBIGUOUS: Tr = Tr::new(
    "plusieurs systèmes possibles : choisissez",
    "several systems possible: choose one",
);
pub const UNKNOWN: Tr = Tr::new(
    "système inconnu : laissé en place",
    "unknown system: left in place",
);

pub fn resolved(l: Lang, system: &str) -> String {
    tr!(l, "résolu : {}", "resolved: {}", system_name(system))
}

pub const OTHER_SYSTEM: Tr = Tr::new("Autre système…", "Other system…");

pub fn system_change(l: Lang, from: &str, to: &str) -> String {
    tr!(
        l,
        "Attention : ce jeu passe de {} à {} ; le core change, ses sauvegardes et états ne suivront pas.",
        "Warning: this game goes from {} to {}; the core changes, its saves and states will not follow.",
        system_name(from),
        system_name(to)
    )
}

pub fn block(l: Lang, b: &TidyBlock) -> String {
    match b {
        TidyBlock::Conflict { existing } => {
            tr!(
                l,
                "un autre fichier occupe déjà roms/{}",
                "another file is already at roms/{}",
                path(existing)
            )
        }
        TidyBlock::Duplicate { existing } => {
            tr!(
                l,
                "doublon : le même fichier est déjà dans roms/{}",
                "duplicate: the same file is already at roms/{}",
                path(existing)
            )
        }
        TidyBlock::MissingReference { name } => {
            tr!(
                l,
                "fichier cité introuvable : {}",
                "referenced file not found: {}",
                clean(name)
            )
        }
        TidyBlock::OutsideReference { name } => tr!(
            l,
            "référence hors du dossier du jeu ou absolue : {}",
            "reference outside the folder of the game, or absolute: {}",
            clean(name)
        ),
        TidyBlock::SharedTrack { name } => {
            tr!(
                l,
                "piste utilisée par deux jeux : {}",
                "track used by two games: {}",
                clean(name)
            )
        }
        TidyBlock::UngroupedTracks => tr!(
            l,
            "pistes sans fichier .cue impossibles à regrouper",
            "tracks without a .cue file, cannot be grouped"
        ),
        TidyBlock::Symlink => tr!(
            l,
            "lien symbolique : jamais suivi",
            "symbolic link: never followed"
        ),
        TidyBlock::DestinationNotPlainDir { dir } => tr!(
            l,
            "roms/{} n'est pas un vrai dossier (lien ou fichier)",
            "roms/{} is not a real folder (link or file)",
            path(dir)
        ),
        TidyBlock::OtherVolume => {
            tr!(
                l,
                "sur un autre disque : pas de copie entre disques en 7.1",
                "on another disk: nothing is copied between disks"
            )
        }
        TidyBlock::NoHardLinks => {
            tr!(
                l,
                "système de fichiers sans liens physiques (FAT, exFAT)",
                "file system without hard links (FAT, exFAT)"
            )
        }
        TidyBlock::NonUtf8Path => tr!(
            l,
            "nom de fichier illisible (caractères non UTF-8)",
            "unreadable file name (characters that are not UTF-8)"
        ),
        TidyBlock::PathTooLong => tr!(
            l,
            "chemin de destination trop long pour Windows",
            "destination path too long for Windows"
        ),
        TidyBlock::FolderNamedLikeSystem { name } => tr!(
            l,
            "le dossier à créer porterait le nom d'un système : {}",
            "the folder to create would have the name of a system: {}",
            clean(name)
        ),
        TidyBlock::ChangedSincePlan => {
            tr!(l, "modifié depuis l'aperçu", "changed since the preview")
        }
        TidyBlock::ReadOnlyFile { path: p } => tr!(
            l,
            "fichier en lecture seule : {}. emu-rust ne modifie jamais cet attribut : retirez-le vous-même \
         (Propriétés du fichier, décocher « Lecture seule »), puis relancez le rangement",
            "read-only file: {}. emu-rust never changes this attribute: remove it yourself (file Properties, \
         uncheck \"Read-only\"), then start organizing again",
            root_path(l, p)
        ),
        TidyBlock::NotWritable { dir } => tr!(
            l,
            "écriture refusée dans {} (droits du dossier, disque protégé en écriture, ou un fichier de ce \
         dossier est ouvert dans un autre programme). emu-rust ne modifie jamais ces protections : \
         levez-les vous-même, puis relancez le rangement",
            "cannot write in {} (folder permissions, write-protected disk, or a file of this folder is open \
         in another program). emu-rust never changes these protections: remove them yourself, then start \
         organizing again",
            root_path(l, dir)
        ),
    }
}

pub const BULK_TITLE: Tr = Tr::new(
    "Choix par extension (tous les fichiers encore à choisir) :",
    "Choice by extension (all the files still to be chosen):",
);

pub fn bulk_line(l: Lang, extension: &str, n: usize) -> String {
    tr!(l, ".{} ({n}) :", ".{} ({n}):", clean(extension))
}

pub fn bulk_done(l: Lang, n: u32, extension: &str, system: &str) -> String {
    let s = plural(l, n.into());
    tr!(
        l,
        "{n} fichier(s) .{} rangé(s) vers {}",
        "{n} .{} file{s} assigned to {}",
        clean(extension),
        system_name(system)
    )
}

pub const BIOS_TITLE: Tr = Tr::new(
    "BIOS reconnus (laissés en place) :",
    "BIOS files recognized (left in place):",
);

pub fn bios_found(l: Lang, p: &Path, names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|n| clean(n)).collect();
    tr!(
        l,
        "{} : BIOS connu ({})",
        "{}: known BIOS ({})",
        path(p),
        names.join(", ")
    )
}

pub const BIOS_IMPORT: Tr = Tr::new("Importer ce BIOS…", "Import this BIOS…");
pub const BIOS_UNIT: Tr = Tr::new(
    "BIOS connu : utilisez « Importer ce BIOS… » plutôt que le rangement",
    "Known BIOS: use \"Import this BIOS…\" rather than organizing it",
);

// Execution, report, undo and recovery (FU2b).

pub const BUSY: Tr = Tr::new(
    "Rangement impossible : une autre fenêtre d'emu-rust range déjà les ROMs. Réessayez quand elle aura fini.",
    "Cannot organize: another emu-rust window is already organizing the ROMs. Try again when it is done.",
);

/// A write failure of the library (journal included): `LibraryError::Io`.
pub fn write_error(l: Lang, p: &Path, source: &std::io::Error) -> String {
    if source.kind() == std::io::ErrorKind::InvalidInput {
        return STALE_PREVIEW.get(l).to_owned();
    }
    let cause = source.to_string();
    let line = tr!(
        l,
        "Erreur de fichier : {} ({})",
        "File error: {} ({})",
        path(p),
        clean(&cause)
    );
    match io_hint(l, &cause) {
        Some(hint) => format!("{line} — {hint}"),
        None => line,
    }
}

/// The library refuses a plan made for another roms folder (`ErrorKind::InvalidInput`).
pub const STALE_PREVIEW: Tr = Tr::new(
    "Cet aperçu a été fait pour un autre dossier de ROMs : fermez-le et refaites l'aperçu.",
    "This preview was made for another ROM folder: close it and make the preview again.",
);

/// Replaces the absolute roms folder (as shown) by `roms` in a message built from library paths.
pub fn relativize(message: &str, root: &Path) -> String {
    relativize_as(message, root, "roms")
}

/// Same for another folder shown under `name` (`saves`).
pub fn relativize_as(message: &str, root: &Path, name: &str) -> String {
    let root = path(root);
    if root.is_empty() {
        return message.to_owned();
    }
    message.replace(&format!("{root}/"), &format!("{name}/"))
}

/// Advice added to the line of an unreadable journal that is still in the journal folder.
pub const KEEP_JOURNAL_HINT: Tr = Tr::new(
    "déplacez ce journal hors du dossier des journaux et gardez-le : il permet de retrouver où sont \
         allés les fichiers",
    "move this journal out of the journal folder and keep it: it tells where the files went",
);

/// `TidyRefused`: the reason text of the library, in English like every cause.
pub fn refused(l: Lang, reason: &str) -> String {
    tr!(
        l,
        "Action impossible : {}.",
        "Action not possible: {}.",
        clean(reason)
    )
}

/// The folder and the name of a journal, never its full path.
pub fn journal_name(p: &Path) -> PathBuf {
    let folder = p.parent().and_then(Path::file_name);
    folder.into_iter().chain(p.file_name()).collect()
}

/// Unreadable journal (`LibraryError::Journal`): it blocks tidying and undoing until it is moved away.
pub fn journal_unreadable(l: Lang, p: &Path, message: &str) -> String {
    tr!(
        l,
        "Journal de rangement illisible : {} ({}). Il bloque le rangement et son annulation tant qu'il \
         reste dans le dossier des journaux : déplacez-le ailleurs et gardez-le, il permet de retrouver \
         où sont allés les fichiers.",
        "Unreadable organizing journal: {} ({}). It blocks organizing and undoing as long as it is in \
         the journal folder: move it elsewhere and keep it, it tells where the files went.",
        path(&journal_name(p)),
        clean(message)
    )
}

pub fn other_root(l: Lang, journal: &Path) -> String {
    tr!(
        l,
        "Le journal {} concerne un autre dossier des ROMs : il n'est ni rejoué ni annulable ici, et il \
         bloque le rangement de ce dossier. Lancez d'abord emu-rust sur l'autre dossier des ROMs pour \
         qu'il termine ce rangement ; si cet autre dossier n'existe plus, déplacez ce journal hors du \
         dossier des journaux (gardez-le : il permet de retrouver où sont allés les fichiers).",
        "The journal {} is about another ROM folder: it is neither replayed nor undoable here, and it \
         blocks the reorganization of this folder. First start emu-rust on the other ROM folder so that it \
         finishes that reorganization; if that folder no longer exists, move this journal out of the journal \
         folder (keep it: it tells where the files went).",
        path(&journal_name(journal))
    )
}

pub fn relocate_failed(l: Lang, e: &str) -> String {
    tr!(
        l,
        "Sauvegardes non mises à jour : {}. Ce sera retenté au prochain démarrage.",
        "Saves not updated: {}. This will be tried again at the next start.",
        clean(e)
    )
}

pub const UNDO_INTERRUPTED_FINAL: Tr = Tr::new(
    "L'annulation précédente a été interrompue : elle est définitive. Les jeux qu'elle n'avait pas \
         encore remis en place restent rangés ; déplacez-les à la main si besoin.",
    "The previous undo was interrupted: it is final. The games it had not put back yet stay \
         organized; move them by hand if needed.",
);
pub const RUN_INTERRUPTED_RECOVERED: Tr = Tr::new(
    "Le rangement précédent a été interrompu : le jeu en cours de déplacement a été remis à sa \
         place, les autres restent rangés.",
    "The previous reorganization was interrupted: the game being moved was put back in its place, the \
         others stay organized.",
);

/// `recover_tidy` closed a journal but `last_tidy` could not say whether it was a run or an undo.
pub const INTERRUPTED_RECOVERED: Tr = Tr::new(
    "Un rangement ou une annulation précédente avait été interrompu : la reprise est faite. Les jeux \
         déjà traités restent où ils sont ; consultez le dossier des ROMs si besoin.",
    "A previous reorganization or undo had been interrupted: it has now been recovered. The games \
         already processed stay where they are; check the ROM folder if needed.",
);
/// Start-up recovery while another window holds the tidying lock.
pub const RECOVERY_BUSY: Tr = Tr::new(
    "Reprise du rangement interrompu reportée : une autre fenêtre d'emu-rust range déjà les ROMs. \
         Elle sera faite au prochain démarrage.",
    "Recovery of the interrupted reorganization postponed: another emu-rust window is already organizing \
         the ROMs. It will be done at the next start.",
);
/// `--save-dir` points elsewhere: the identity registries of the usual saves folder are not touched.
pub const IDENTITIES_DEFERRED: Tr = Tr::new(
    "Sauvegardes non mises à jour pour les jeux rangés : un autre dossier de sauvegardes est utilisé \
         (--save-dir). Ce sera fait au prochain démarrage sans --save-dir.",
    "Saves not updated for the organized games: another saves folder is used (--save-dir). It will \
         be done at the next start without --save-dir.",
);

pub const APPLY_UPDATING: Tr = Tr::new(
    "« Ranger » sera disponible une fois l'aperçu à jour.",
    "\"Organize\" will be available once the preview is up to date.",
);
pub const UNDO: Tr = Tr::new(
    "Annuler le dernier rangement…",
    "Undo the last reorganization…",
);
pub const UNDO_CONFIRM_YES: Tr =
    Tr::new("Oui, annuler ce rangement", "Yes, undo this reorganization");
pub const UNDO_CONFIRM_NO: Tr = Tr::new("Non, garder le rangement", "No, keep it");

pub fn undo_confirm(l: Lang, moved: u64, unix: i64) -> String {
    let s = plural(l, moved);
    tr!(
        l,
        "Annuler le rangement du {} ({moved} fichier(s) déplacé(s)) ? Les jeux reviennent à leur place \
         d'origine. Une seule annulation est possible, et elle ne peut pas être arrêtée en cours de \
         route.",
        "Undo the reorganization of {} ({moved} file{s} moved)? The games go back to their original place. \
         Only one undo is possible, and it cannot be stopped along the way.",
        local_date(l, unix)
    )
}
pub const NEW_ANALYSIS: Tr = Tr::new("Nouvelle analyse", "New analysis");
pub const STOP_RUN: Tr = Tr::new(
    "Arrêter après le jeu en cours",
    "Stop after the current game",
);

pub fn last_tidy(l: Lang, moved: u64, unix: i64) -> String {
    let s = plural(l, moved);
    let date = local_date(l, unix);
    tr!(
        l,
        "Dernier rangement : {date}, {moved} fichier(s) déplacé(s).",
        "Last reorganization: {date}, {moved} file{s} moved."
    )
}

const DATE: Tr = Tr::new("%d/%m/%Y à %H:%M", "%Y-%m-%d at %H:%M");

/// `JJ/MM/AAAA à HH:MM` in French, `YYYY-MM-DD at HH:MM` in English, local time (the journal stores Unix seconds); UTC when the local offset is unknown.
fn local_date(l: Lang, unix: i64) -> String {
    use chrono::{Local, TimeZone, Utc};
    match Local.timestamp_opt(unix, 0).single() {
        Some(t) => t.format(DATE.get(l)).to_string(),
        None => Utc.timestamp_opt(unix, 0).single().map_or_else(
            || unix.to_string(),
            |t| format!("{} UTC", t.format(DATE.get(l))),
        ),
    }
}

pub fn running(l: Lang, kind_undo: bool, done: u64, total: u64) -> String {
    let s = plural(l, total);
    if kind_undo {
        tr!(
            l,
            "Annulation du rangement… {done} / {total} jeu(x)",
            "Undoing the reorganization… {done} / {total} game{s}"
        )
    } else {
        tr!(
            l,
            "Rangement… {done} / {total} jeu(x)",
            "Organizing… {done} / {total} game{s}"
        )
    }
}

pub const REPORT_TIDY: Tr = Tr::new("Rapport du rangement", "Reorganization report");
pub const REPORT_UNDO: Tr = Tr::new("Rapport de l'annulation", "Undo report");
pub const REPORT_RECOVERY: Tr = Tr::new(
    "Reprise d'un rangement interrompu",
    "Recovery of an interrupted reorganization",
);
pub const CANCELLED: Tr = Tr::new(
    "Arrêté à votre demande : les jeux déjà traités le restent.",
    "Stopped at your request: the games already processed stay where they are now.",
);
pub const UNDO_CANCELLED: Tr = Tr::new(
    "Annulation interrompue : elle est définitive. Les jeux qu'elle n'avait pas encore remis en \
         place restent rangés ; déplacez-les à la main si besoin.",
    "Undo interrupted: it is final. The games it had not put back yet stay organized; move them by hand if needed.",
);
pub const UNDO_ALL_BACK: Tr = Tr::new(
    "Annulation terminée : les jeux sont revenus à leur place d'origine.",
    "Undo finished: the games are back in their original place.",
);
pub const UNDO_SOME_LEFT: Tr = Tr::new(
    "Annulation terminée, sauf pour les jeux ci-dessous : ils restent rangés (déplacez-les à la main si besoin).",
    "Undo finished, except for the games below: they stay organized (move them by hand if needed).",
);
pub const UNDO_LEFT_TITLE: Tr = Tr::new("Restés rangés :", "Still organized:");
pub const AFTER_ERROR: Tr = Tr::new(
    "Les jeux déjà traités restent rangés.",
    "The games already processed stay organized.",
);
pub const RUN_INTERRUPTED: Tr = Tr::new(
    "Tâche interrompue : relancez emu-rust pour terminer la reprise.",
    "Task interrupted: restart emu-rust to finish the recovery.",
);

pub fn moved(l: Lang, files: usize, dirs_created: u64, dirs_removed: u64) -> String {
    tr!(
        l,
        "Fichiers déplacés : {files} · dossiers créés : {dirs_created} · dossiers retirés : {dirs_removed}",
        "Files moved: {files} · folders created: {dirs_created} · folders removed: {dirs_removed}"
    )
}

pub const LEFT_TITLE: Tr = Tr::new("Laissés en place :", "Left in place:");
pub const EXTRA_NAMES_TITLE: Tr = Tr::new(
    "Deux noms pour le même fichier :",
    "Two names for the same file:",
);

/// `remove` and `keep` are already shown relative (`roms/…`). Same file, so nothing is lost either way.
pub fn extra_name(l: Lang, remove: &Path, keep: &Path) -> String {
    tr!(
        l,
        "{} n'a pas pu être retiré (lecture seule ou écriture refusée) ; emu-rust ne change jamais ces \
         protections. {} est gardé : levez la protection de {} vous-même (Propriétés, « Lecture seule \
         »), puis retirez ce nom.",
        "{} could not be removed (read-only or write refused); emu-rust never changes these protections. \
         {} is kept: remove the protection of {} yourself (Properties, \"Read-only\"), then remove this \
         name.",
        path(remove),
        path(keep),
        path(remove)
    )
}

pub const ERRORS_TITLE: Tr = Tr::new("Erreurs :", "Errors:");
pub const SKIPPED_TITLE: Tr = Tr::new("Sauvegardes non mises à jour :", "Saves not updated:");

/// A problem of a run written to the « Journal » (English), prefixed with what was running.
pub fn journal_line(kind: super::exec::RunKind, line: &str) -> String {
    let what = match kind {
        super::exec::RunKind::Tidy => "organizing ROMs",
        super::exec::RunKind::Undo => "undoing the reorganization",
        super::exec::RunKind::Recovery => "recovering the reorganization",
        super::exec::RunKind::Switch => "switching system",
    };
    format!("{what}: {line}")
}

/// The analysis of « Ranger les ROMs… » failed (written to the « Journal »).
pub fn journal_analysis(e: &str) -> String {
    format!("organizing analysis: {e}")
}

pub fn left(l: Lang, p: &Path, b: &TidyBlock) -> String {
    tr!(l, "{} : {}", "{}: {}", path(p), block(l, b))
}

pub fn error_line(l: Lang, p: &Path, message: &str) -> String {
    match io_hint(l, message) {
        Some(hint) => tr!(
            l,
            "{} : {} — {hint}",
            "{}: {} — {hint}",
            path(p),
            clean(message)
        ),
        None => tr!(l, "{} : {}", "{}: {}", path(p), clean(message)),
    }
}

/// Windows sharing / lock violation (`ERROR_SHARING_VIOLATION` 32, `ERROR_LOCK_VIOLATION` 33), recognized in the
/// `io::Error` text the library reports (`… (os error 32)`): its system wording does not say what to do. Those
/// codes cannot come out of a rename or a hard link on Unix (EPIPE, EDOM), so the check is not `cfg`-gated.
fn io_hint(l: Lang, message: &str) -> Option<&'static str> {
    let code = message
        .trim_end()
        .strip_suffix(')')?
        .rsplit_once("(os error ")?
        .1;
    matches!(code, "32" | "33").then_some(SHARING_HINT.get(l))
}

pub const SHARING_HINT: Tr = Tr::new(
    "fichier ouvert par un autre programme : fermez-le, puis relancez le rangement (le jeu est resté à sa place)",
    "file open in another program: close it, then start organizing again (the game stayed in its place)",
);

// ---- switch to an official system (ADR 0025 §10) ------------------------------------------------------------

pub const SWITCH_TITLE: Tr = Tr::new(
    "Basculer vers le système officiel",
    "Switch to the official system",
);
pub const SWITCH_ANALYSING: Tr = Tr::new("Analyse de la bascule… ", "Analyzing the switch… ");
pub const SWITCH_START: Tr = Tr::new("Basculer", "Switch");
pub const SWITCH_START_RECOMMENDED: Tr = Tr::new("Basculer (recommandé)", "Switch (recommended)");
pub const SWITCH_LATER: Tr = Tr::new("Plus tard", "Later");
pub const SWITCH_NOT_THIS_ONE: Tr = Tr::new(
    "Non, ce n'est pas la même machine",
    "No, it is not the same machine",
);
pub const SWITCH_UNCERTAIN_YES: Tr = Tr::new("Oui, basculer", "Yes, switch");
pub const SWITCH_REPORT: Tr = Tr::new("Rapport de la bascule", "Switch report");
pub const SWITCH_BANNER_DISMISS: Tr = Tr::new("Fermer", "Close");
pub const SWITCH_SETTINGS_BUTTON: Tr = Tr::new("Basculer…", "Switch…");
pub const SWITCH_KEYS_TITLE: Tr = Tr::new(
    "Vos touches et celles du système officiel sont différentes :",
    "Your keys and those of the official system are different:",
);
pub const SWITCH_KEYS_USER: Tr = Tr::new("Garder vos touches", "Keep your keys");
pub const SWITCH_KEYS_OFFICIAL: Tr = Tr::new(
    "Garder celles du système officiel",
    "Keep those of the official system",
);
pub const SWITCH_CORE_NOTE: Tr = Tr::new(
    "Votre core reste le premier choix pour ce système ; le core recommandé reste disponible dans l'écran Cores.",
    "Your core stays the first choice for this system; the recommended core is still available on the Cores screen.",
);
pub const SWITCH_BLOCKED_TITLE: Tr = Tr::new(
    "Jeux à régler avant de basculer :",
    "Games to sort out before switching:",
);
pub const SWITCH_BLOCKED_HINT: Tr = Tr::new(
    "La bascule n'est pas proposée tant qu'il en reste : réglez-les (déplacez, renommez ou supprimez \
         ces fichiers), puis relancez la bascule.",
    "The switch is not offered while some are left: sort them out (move, rename or delete these \
         files), then start the switch again.",
);
pub const SWITCH_NO_OFFICIAL: Tr = Tr::new(
    "Système officiel introuvable : bascule impossible.",
    "Official system not found: cannot switch.",
);
pub const SWITCH_JOURNAL_OPEN: Tr = Tr::new(
    "Une bascule est déjà en cours : terminez-la d'abord.",
    "A switch is already in progress: finish it first.",
);

pub fn switch_banner(l: Lang, official: &str) -> String {
    tr!(
        l,
        "emu-rust prend désormais en charge {official} officiellement.",
        "emu-rust now supports {official} officially."
    )
}

pub fn switch_banner_uncertain(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Une machine officielle porte le même nom de dossier que « {name} » : est-ce la même machine ?",
        "An official machine has the same folder name as \"{name}\": is it the same machine?"
    )
}

pub fn switch_intro(l: Lang, official: &str, kind: emu_library::SwitchKind) -> String {
    match kind {
        emu_library::SwitchKind::NeedsMove => tr!(
            l,
            "Vos jeux de ce système seront rangés dans le dossier de {official} par le rangement, puis le \
         système personnalisé sera retiré.",
            "Your games of this system will be moved to the folder of {official}, then the custom system will be \
                 removed."
        ),
        emu_library::SwitchKind::Uncertain => tr!(
            l,
            "Le dossier est le même que celui de {official} : si c'est la même machine, vos jeux, favoris et \
         jaquettes restent tels quels et le système personnalisé est retiré.",
            "The folder is the same as the one of {official}: if it is the same machine, your games, \
         favorites and covers stay as they are and the custom system is removed."
        ),
        _ => tr!(
            l,
            "Le dossier est déjà celui de {official} : aucun fichier n'est déplacé ; vos jeux, favoris et \
         jaquettes restent tels quels et le système personnalisé est retiré.",
            "The folder is already the one of {official}: no file is moved; your games, favorites and covers \
         stay as they are and the custom system is removed."
        ),
    }
}

pub const SWITCH_DEFINITIVE: Tr = Tr::new(
    "Cette bascule est définitive : le système personnalisé retiré ne se restaure pas.",
    "This switch is final: the custom system it removes cannot be restored.",
);
pub const SWITCH_UNDOABLE: Tr = Tr::new(
    "Annulable tant que vous ne rangez rien d'autre : « Annuler le dernier rangement » remet les \
         jeux en place et restaure le système personnalisé. Les jaquettes renommées ne sont pas défaites \
         (elles se retéléchargent sur action).",
    "Can be undone as long as you organize nothing else: \"Undo the last reorganization\" puts the games \
         back and restores the custom system. Renamed covers are not undone (they can be downloaded \
         again on request).",
);

pub fn switch_units(l: Lang, units: usize, files: usize) -> String {
    let [game, file] = [units, files].map(|n| plural(l, n as u64));
    tr!(
        l,
        "{units} jeu(x) à déplacer ({files} fichier(s)).",
        "{units} game{game} to move ({files} file{file})."
    )
}

pub fn switch_frozen(l: Lang, n: usize, official: &str) -> String {
    let s = plural(l, n as u64);
    let tab = crate::ui::tabs::SettingsTab::Custom.label().get(l);
    tr!(
        l,
        "{n} jeu(x) que {official} ne reconnaît pas : gardés, masqués, jusqu'à « Oublier ses jeux » (Réglages › {tab}).",
        "{n} game{s} that {official} does not recognize: kept, hidden, until \"Forget its games\" (Settings › {tab})."
    )
}

pub fn switch_ignored(l: Lang, n: usize, custom_id: &str, official: &str) -> String {
    let (s, stay, them) = if n == 1 {
        ("", "stays", "it")
    } else {
        ("s", "stay", "them")
    };
    tr!(
        l,
        "{n} fichier(s) restent dans roms/{custom_id}/ : {official} ne les reconnaît pas.",
        "{n} file{s} {stay} in roms/{custom_id}/: {official} does not recognize {them}."
    )
}

pub fn switch_done(l: Lang, official: &str) -> String {
    tr!(
        l,
        "Bascule faite : {official} est maintenant pris en charge officiellement.",
        "Switch done: {official} is now officially supported."
    )
}

pub fn switch_undone(l: Lang, custom: &str) -> String {
    tr!(
        l,
        "Bascule annulée : le système personnalisé « {custom} » est de retour.",
        "Switch undone: the custom system \"{custom}\" is back."
    )
}

pub fn switch_incomplete(l: Lang, n: usize, custom_id: &str) -> String {
    let (s, are, them) = if n == 1 {
        ("", "is", "it")
    } else {
        ("s", "are", "them")
    };
    tr!(
        l,
        "Bascule incomplète : {n} jeu(x) restent dans roms/{custom_id}/ ; résolvez-les puis relancez la bascule.",
        "Switch incomplete: {n} game{s} {are} still in roms/{custom_id}/; sort {them} out, then start the switch again."
    )
}

pub fn switch_end_failed(l: Lang, reason: &str) -> String {
    tr!(
        l,
        "La fin de la bascule n'a pas pu se faire : {reason}. Elle sera retentée au prochain démarrage ; \
         aucun rangement ni aucune annulation n'est possible d'ici là.",
        "The switch could not be finished: {reason}. It will be tried again at the next start; until then, ROMs \
             cannot be organized and nothing can be undone."
    )
}

pub fn switch_config_unreadable(l: Lang, e: &std::io::Error) -> String {
    tr!(
        l,
        "fichier des réglages inaccessible : {e}",
        "the settings file cannot be accessed: {e}"
    )
}

pub const SWITCH_CONFIG_LOCKED: Tr = Tr::new(
    "le fichier des réglages est invalide : il n'est pas réécrit",
    "the settings file is invalid: it is not rewritten",
);
pub const SWITCH_CONFIG_TOO_LARGE: Tr = Tr::new(
    "le fichier des réglages est trop gros",
    "the settings file is too big",
);

pub fn switch_settings_failed(l: Lang, reason: &str) -> String {
    tr!(
        l,
        "Touches et core non repris ({reason}) : la fin de la bascule est repoussée au prochain démarrage.",
        "Keys and core not carried over ({reason}): the end of the switch is postponed to the next start."
    )
}

pub const SWITCH_INTERRUPTED: Tr = Tr::new(
    "Bascule interrompue : relancez la bascule pour déplacer les jeux restants.",
    "Switch interrupted: start the switch again to move the remaining games.",
);
pub fn switch_end_banner(
    l: Lang,
    custom_id: &str,
    block: super::switch::EndBlock,
    retired: &str,
) -> String {
    use super::switch::EndBlock;
    let why = match block {
        EndBlock::PlaceTaken => tr!(
            l,
            "systems/{custom_id}.toml existe déjà",
            "systems/{custom_id}.toml already exists"
        ),
        EndBlock::RetiredMissing => {
            tr!(
                l,
                "fichier retiré introuvable : remettez systems/.retired/{retired} puis relancez",
                "removed file not found: put systems/.retired/{retired} back, then try again"
            )
        }
        EndBlock::Other => tr!(l, "voir le Journal", "see the Log"),
    };
    tr!(
        l,
        "Bascule de « {custom_id} » à terminer : {why}.",
        "The switch of \"{custom_id}\" is not finished: {why}."
    )
}

pub const SWITCH_END_DUE: Tr = Tr::new(
    "Une bascule attend sa fin : relancez-la ci-dessous.",
    "A switch is waiting to be finished: start it again below.",
);
pub const SWITCH_END_RETRY: Tr = Tr::new("Terminer la bascule", "Finish the switch");
pub const SWITCH_REMOVE_AND_END: Tr = Tr::new(
    "Retirer ce système et terminer la bascule",
    "Remove this system and finish the switch",
);

pub const SWITCH_UNDO: Tr = Tr::new("Annuler la bascule…", "Undo the switch…");
pub const SWITCH_UNDO_REFUSED_UNIT: Tr = Tr::new(
    "Annulation de la bascule impossible : un jeu ne peut pas revenir (fichier changé ou place d'origine occupée).",
    "Cannot undo the switch: a game cannot go back (file changed, or original place taken).",
);
pub const SWITCH_UNDO_REFUSED_MISSING: Tr = Tr::new(
    "Annulation de la bascule impossible : le fichier retiré du système personnalisé est \
         introuvable, remettez-le dans systems/.retired/.",
    "Cannot undo the switch: the removed file of the custom system was not found, put it back in systems/.retired/.",
);

pub fn switch_undo_recreated(l: Lang, id: &str) -> String {
    tr!(
        l,
        "Annulation de la bascule impossible : le système personnalisé a été recréé, supprimez d'abord \
         le système ({}).",
        "Cannot undo the switch: the custom system was created again, delete the system first ({}).",
        clean(id)
    )
}

pub fn switch_undo_confirm(l: Lang, moved: u64, unix: i64) -> String {
    let s = plural(l, moved);
    tr!(
        l,
        "Annuler la bascule du {} ({moved} fichier(s) déplacé(s)) ? Les jeux reviennent à leur place \
         d'origine et le système personnalisé est restauré. Une seule annulation est possible, et elle \
         ne peut pas être arrêtée en cours de route.",
        "Undo the switch of {} ({moved} file{s} moved)? The games go back to their original place and \
         the custom system is restored. Only one undo is possible, and it cannot be stopped along the \
         way.",
        local_date(l, unix)
    )
}

pub fn and_more(l: Lang, n: usize) -> String {
    tr!(l, "… et {n} autre(s)", "… and {n} more")
}
