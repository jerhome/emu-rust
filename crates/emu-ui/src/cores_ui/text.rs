//! User-facing strings of the cores screen.

use emu_assets::cores::{CoreError, FirmwareState};

use crate::lang::{Lang, Message, Tr, tr};

pub const TITLE: Tr = Tr::same("Cores");
pub const BACK: Tr = Tr::new("Retour", "Back");
pub const REFRESH: Tr = Tr::new("Vérifier les mises à jour", "Check for updates");
pub const REFRESHING: Tr = Tr::new("Vérification du catalogue…", "Checking the catalog…");
pub const INSTALL_RECOMMENDED: Tr = Tr::new(
    "Installer les cores recommandés",
    "Install the recommended cores",
);
pub const NAV_HINT: Tr = Tr::new(
    "Flèches / Tab : naviguer · Ctrl+Tab : onglet suivant · Entrée : valider · Échap : retour (ou fermer le détail)",
    "Arrow keys / Tab: move · Ctrl+Tab: next tab · Enter: select · Esc: back (or close the details)",
);
pub const NO_MANAGER: Tr = Tr::new(
    "Gestionnaire de cores indisponible",
    "The core manager is not available",
);
pub const OFFICIAL_SOURCE: Tr = Tr::new(
    "Source : buildbot officiel de libretro (https://buildbot.libretro.com)",
    "Source: official libretro buildbot (https://buildbot.libretro.com)",
);
pub const NEVER_CHECKED: Tr = Tr::new(
    "Catalogue jamais vérifié : aucune mise à jour connue.",
    "Catalog never checked: no known update.",
);

pub const SCOPE_RELEASE: Tr = Tr::new("Systèmes pris en charge", "Supported systems");
pub const SCOPE_ALL: Tr = Tr::new("Tous les cores du catalogue", "All cores in the catalog");
pub const SEARCH: Tr = Tr::new("Recherche", "Search");

pub const INSTALL: Tr = Tr::new("Installer", "Install");
pub const UPDATE: Tr = Tr::new("Mettre à jour", "Update");
pub const REINSTALL: Tr = Tr::new("Réinstaller", "Reinstall");
pub const REMOVE: Tr = Tr::new("Supprimer", "Delete");
pub const ROLLBACK: Tr = Tr::new("Version précédente", "Previous version");
pub const PIN: Tr = Tr::new("Épingler", "Pin");
pub const UNPIN: Tr = Tr::new("Désépingler", "Unpin");
pub const DETAILS: Tr = Tr::new("Détails", "Details");
pub const CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const CONFIRM_REMOVE_YES: Tr = Tr::new("Oui, supprimer", "Yes, delete");
pub const CONFIRM_REMOVE_NO: Tr = Tr::new("Non", "No");
pub const IN_USE: Tr = Tr::new("en cours d'utilisation", "in use");
pub const MANUAL: Tr = Tr::new("manuel", "manual");
pub const OP_REMOVING: Tr = Tr::new("Suppression", "Deleting");
pub const OP_ROLLING_BACK: Tr = Tr::new(
    "Retour à la version précédente",
    "Going back to the previous version",
);
pub const OP_PINNING: Tr = Tr::new("Mise à jour de l'épinglage", "Updating the pin");
pub const ROLLBACK_TAMPERED: Tr = Tr::new(
    "Retour impossible : le fichier du core ne correspond plus à son enregistrement (modifié ou installation \
     interrompue). Réinstaller le core.",
    "Cannot go back: the file of the core no longer matches its record (changed, or interrupted installation). \
     Reinstall the core.",
);
pub const RECOMMENDED: Tr = Tr::new("recommandé", "recommended");

pub const STATE_UP_TO_DATE: Tr = Tr::new("à jour", "up to date");
pub const STATE_UPDATE: Tr = Tr::new("mise à jour disponible", "update available");
pub const STATE_MANUAL: Tr = Tr::new("manuel", "manual");
pub const STATE_TAMPERED: Tr = Tr::new("altéré : réinstaller", "altered: reinstall");
pub const STATE_NOT_INSTALLED: Tr = Tr::new("non installé", "not installed");
pub const STATE_PINNED: Tr = Tr::new("épinglé", "pinned");

pub const DETAIL_EXTENSIONS: Tr = Tr::same("Extensions");
pub const DETAIL_FIRMWARE: Tr = Tr::same("BIOS");
pub const DETAIL_NO_FIRMWARE: Tr = Tr::new(
    "Aucun BIOS déclaré par ce core.",
    "This core declares no BIOS.",
);
pub const DETAIL_SYSTEM_DIR: Tr = Tr::new("Dossier des BIOS", "BIOS folder");
pub const DETAIL_FIRMWARE_NOTE: Tr = Tr::new(
    "Les BIOS ne sont jamais téléchargés : à copier dans le dossier ci-dessus.",
    "BIOS files are never downloaded: copy yours to the folder above.",
);
pub const FIRMWARE_OPTIONAL: Tr = Tr::new("optionnel", "optional");
pub const FIRMWARE_REQUIRED: Tr = Tr::new("requis", "required");
pub const DETAIL_CLOSE: Tr = Tr::new("Fermer le détail", "Close the details");

pub fn nothing_to_show(l: Lang) -> String {
    tr!(
        l,
        "Aucun core à afficher. Effacez la recherche, ou utilisez « {} » pour recharger le catalogue.",
        "No core to show. Clear the search, or use \"{}\" to reload the catalog.",
        REFRESH.get(l)
    )
}

pub fn no_catalog_hint(l: Lang) -> String {
    tr!(
        l,
        "Catalogue vide : « {} » le télécharge.",
        "Empty catalog: \"{}\" downloads it.",
        REFRESH.get(l)
    )
}

/// Label in front of a field: « Utilisateur : ».
pub fn field_label(l: Lang, label: &str) -> String {
    tr!(l, "{label} :", "{label}:")
}

pub const NO_MANAGER_HERE: Tr = Tr::new(
    "gestionnaire de cores indisponible sur cette plate-forme (cores manuels uniquement)",
    "core manager not available on this platform (cores added by hand only)",
);

pub fn invalid_buildbot_url(l: Lang, e: &dyn std::fmt::Display) -> String {
    tr!(
        l,
        "[cores] buildbot_url invalide : {e}",
        "[cores] invalid buildbot_url: {e}"
    )
}

pub fn http_client_failed(l: Lang, e: &dyn std::fmt::Display) -> String {
    tr!(l, "client HTTP : {e}", "HTTP client: {e}")
}

pub fn core_manager_failed(l: Lang, e: &dyn std::fmt::Display) -> String {
    tr!(l, "gestionnaire de cores : {e}", "core manager: {e}")
}

pub fn free_bios_failed(l: Lang, e: &dyn std::fmt::Display) -> String {
    tr!(l, "BIOS libres : {e}", "free BIOS files: {e}")
}

/// « label : value ».
pub fn labeled(l: Lang, label: &str, value: &str) -> String {
    tr!(l, "{label} : {value}", "{label}: {value}")
}

pub fn source_custom(l: Lang, url: &str) -> String {
    tr!(
        l,
        "Source NON officielle (config.toml) : {url}",
        "UNOFFICIAL source (config.toml): {url}"
    )
}

pub fn checked_ago(l: Lang, secs: u64) -> String {
    const NOW: Tr = Tr::new(
        "Catalogue vérifié à l'instant.",
        "Catalog checked just now.",
    );
    let (n, unit) = match secs {
        0..=59 => return NOW.get(l).to_owned(),
        60..=3599 => (secs / 60, Tr::same("min")),
        3600..=86_399 => (secs / 3600, Tr::same("h")),
        _ => (secs / 86_400, Tr::new("j", "d")),
    };
    let unit = unit.get(l);
    tr!(
        l,
        "Catalogue vérifié il y a {n} {unit}.",
        "Catalog checked {n} {unit} ago."
    )
}

pub fn update_all(l: Lang, n: usize) -> String {
    tr!(l, "Tout mettre à jour ({n})", "Update all ({n})")
}

pub fn available(l: Lang, date: impl std::fmt::Display) -> String {
    tr!(l, "disponible : {date}", "available: {date}")
}

pub fn installed(l: Lang, date: impl std::fmt::Display) -> String {
    tr!(l, "installé : {date}", "installed: {date}")
}

pub fn confirm_remove(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Supprimer {name} ? Les sauvegardes sont conservées.",
        "Delete {name}? Your saves are kept."
    )
}

pub fn firmware_summary(l: Lang, missing: usize, wrong: usize) -> String {
    let missing = (missing > 0).then(|| tr!(l, "{missing} manquant(s)", "{missing} missing"));
    let wrong = match wrong {
        0 => None,
        1 => Some(tr!(l, "1 empreinte inattendue", "1 unexpected hash")),
        n => Some(tr!(
            l,
            "{n} empreintes inattendues",
            "{n} unexpected hashes"
        )),
    };
    let parts: Vec<String> = missing.into_iter().chain(wrong).collect();
    if parts.is_empty() {
        return String::new();
    }
    labeled(l, DETAIL_FIRMWARE.get(l), &parts.join(", "))
}

/// [`firmware_state`] of the file `path`: a wrong hash on a PlayStation region name says which region the dump is.
pub fn firmware_state_for(l: Lang, path: &str, state: &FirmwareState) -> String {
    if let FirmwareState::WrongHash { md5 } = state
        && let Some(t) = crate::ps1_bios::wrong_region_text(l, path, md5)
    {
        return t;
    }
    firmware_state(l, state)
}

pub fn firmware_state(l: Lang, state: &FirmwareState) -> String {
    match state {
        FirmwareState::Ok => tr!(l, "présent", "present"),
        FirmwareState::Missing => tr!(l, "manquant", "missing"),
        FirmwareState::WrongHash { md5 } => {
            let hex: String = md5.iter().map(|b| format!("{b:02x}")).collect();
            tr!(
                l,
                "empreinte inattendue (md5 {hex})",
                "unexpected hash (md5 {hex})"
            )
        }
        FirmwareState::Unverified => tr!(
            l,
            "présent (non vérifiable)",
            "present (cannot be verified)"
        ),
        FirmwareState::Free { label } => tr!(
            l,
            "BIOS libre installé ({})",
            "free BIOS installed ({})",
            l.pick(label)
        ),
        FirmwareState::Unreadable(e) => tr!(l, "illisible : {e}", "unreadable: {e}"),
        FirmwareState::CoreFallback { label } => tr!(
            l,
            "absent : {} utilisé à la place (original recommandé)",
            "missing: {} used instead (original recommended)",
            l.pick(label)
        ),
        FirmwareState::Builtin { label } => tr!(
            l,
            "intégré au core ({})",
            "built into the core ({})",
            l.pick(label)
        ),
    }
}

/// Row of a core whose table falls back to a built-in ROM: « AROS intégré — Kickstart recommandé » (never shown as
/// an error).
pub fn core_fallback(l: Lang, label: &str, wanted: &str) -> String {
    let short = label.split(" (").next().unwrap_or(label);
    let kind = if wanted.to_ascii_lowercase().starts_with("kick") {
        Tr::same("Kickstart")
    } else {
        Tr::new("BIOS d'origine", "original BIOS")
    };
    tr!(
        l,
        "{short} intégré — {} recommandé ({wanted})",
        "{short} built in — {} recommended ({wanted})",
        kind.get(l)
    )
}

/// [`core_fallback`] for a region table (`files`: one BIOS per region, PlayStation) and the files of the table
/// already present (`others`, another region's BIOS: the core may use it).
pub fn core_fallback_files(
    l: Lang,
    label: &str,
    wanted: &str,
    files: &[String],
    others: &[String],
) -> String {
    let mut text = if files.len() > 1 {
        let short = label.split(" (").next().unwrap_or(label);
        let (last, first) = files.split_last().unwrap_or((&files[0], &[]));
        tr!(
            l,
            "{short} intégré — BIOS d'origine recommandé ({} ou {last} selon la région)",
            "{short} built in — original BIOS recommended ({} or {last} depending on the region)",
            first.join(", ")
        )
    } else {
        core_fallback(l, label, wanted)
    };
    if !others.is_empty() {
        text.push_str(&tr!(
            l,
            " ; présent : {}",
            "; present: {}",
            others.join(", ")
        ));
    }
    text
}

/// `seen`: region / alias of a PlayStation file (« BIOS présent (scph5501.bin, USA, copie de SCPH-7001) »).
pub fn required_ok(l: Lang, wanted: &str, seen: Option<&crate::ps1_bios::Ps1Seen>) -> String {
    let extra = seen
        .map(|seen| crate::ps1_bios::present_suffix(l, seen))
        .unwrap_or_default();
    tr!(
        l,
        "BIOS présent ({wanted}{extra})",
        "BIOS present ({wanted}{extra})"
    )
}

pub fn required_problem(l: Lang, wanted: &str, state: &FirmwareState) -> String {
    labeled(l, wanted, &firmware_state_for(l, wanted, state))
}

/// Detail view: the state of `path`, with the region of a PlayStation file when present. `sha1_only`: the file is
/// checked against a sha1 alone, so its md5 is not shown.
pub fn firmware_detail_state(
    l: Lang,
    path: &str,
    state: &FirmwareState,
    seen: Option<&crate::ps1_bios::Ps1Seen>,
    sha1_only: bool,
) -> String {
    if sha1_only && matches!(state, FirmwareState::WrongHash { .. }) {
        return tr!(l, "empreinte inattendue", "unexpected hash");
    }
    let mut s = firmware_state_for(l, path, state);
    if matches!(state, FirmwareState::Ok | FirmwareState::Unverified)
        && let Some(seen) = seen
    {
        s.push_str(&crate::ps1_bios::present_suffix(l, seen));
    }
    s
}

// ---- Original files (7.1, ADR 0023 §5) ------------------------------------------------------------------------

pub const ENHANCED_BY: Tr = Tr::new(
    "Peut être amélioré par un fichier d'origine :",
    "Can be improved by an original file:",
);
pub const NEVER_DOWNLOADED: Tr = Tr::new(
    "emu-rust ne télécharge jamais ce fichier ; il doit provenir de votre propre machine.",
    "emu-rust never downloads this file; it must come from your own machine.",
);

/// « gba_bios.bin (Game Boy Advance) — absent · écran de démarrage… ». `file`, `system` and `benefit` come from
/// `cores.toml` and the catalogue (trusted, embedded).
pub fn enhancement_line(
    l: Lang,
    file: &str,
    system: &str,
    state: crate::firmware_hints::HintState,
    benefit: &str,
) -> String {
    use crate::firmware_hints::HintState;
    let state = match state {
        HintState::Present => Tr::new("présent et vérifié", "present and verified"),
        HintState::Missing => Tr::new("absent", "missing"),
        HintState::WrongHash => {
            Tr::new("présent, empreinte inattendue", "present, unexpected hash")
        }
        HintState::Unverified => Tr::new("présent, non vérifiable", "present, cannot be verified"),
    };
    format!("{file} ({system}) — {} · {benefit}", state.get(l))
}

// ---- « Importer un BIOS… » (design v3.0 §2.2) -------------------------------------------------------------

pub const IMPORT_BUTTON: Tr = Tr::new("Importer un BIOS…", "Import a BIOS…");
pub const IMPORT_KICKSTART: Tr = Tr::new("Importer un Kickstart…", "Import a Kickstart…");
pub const IMPORT_ONE: Tr = Tr::new("Importer…", "Import…");
pub const IMPORT_TITLE: Tr = Tr::new("Importer un BIOS", "Import a BIOS");
pub const IMPORT_NATIVE_OPEN: Tr = Tr::new(
    "Choisissez le fichier dans la fenêtre du système…",
    "Choose the file in the window that just opened…",
);
pub const IMPORT_WORKING: Tr = Tr::new("Vérification du fichier…", "Checking the file…");
pub const IMPORT_NOTHING: Tr = Tr::new(
    "Rien à importer : le fichier est déjà installé.",
    "Nothing to import: the file is already installed.",
);
pub const IMPORT_KNOWN: Tr = Tr::new(
    "Fichier reconnu. Il sera copié dans le dossier des BIOS sous :",
    "File recognized. It will be copied to the BIOS folder as:",
);
pub const IMPORT_DO: Tr = Tr::new("Importer", "Import");
pub const IMPORT_REPLACE: Tr = Tr::new(
    "Remplacer les fichiers existants",
    "Replace the existing files",
);
pub const IMPORT_REPLACE_NOTE: Tr = Tr::new(
    "Un fichier existant n'est jamais effacé : il est renommé <nom>.user-<date> avant le remplacement.",
    "An existing file is never deleted: it is renamed <name>.user-<date> before the replacement.",
);
pub const IMPORT_ROM_KEY: Tr = Tr::new(
    "Clé des ROM chiffrées d'Amiga Forever : elle sera copiée sous le nom rom.key (non vérifiée).",
    "Key of the encrypted ROMs of Amiga Forever: it will be copied under the name rom.key (not verified).",
);
pub const IMPORT_FORCE: Tr = Tr::new(
    "Importer quand même (non vérifié)…",
    "Import anyway (not verified)…",
);
pub const IMPORT_CHOOSE_NAME: Tr = Tr::new(
    "Nom sous lequel le core attend ce fichier :",
    "Name the core expects for this file:",
);
pub const IMPORT_FILTER_HINT: Tr = Tr::new("filtrer (ex. kick, A500)", "filter (e.g. kick, A500)");
pub const IMPORT_UNVERIFIED: Tr = Tr::new("Importer (non vérifié)", "Import (not verified)");
pub const OK: Tr = Tr::same("OK");

pub fn import_wanted(l: Lang, name: &str) -> String {
    tr!(l, "Fichier attendu : {name}", "Expected file: {name}")
}

pub fn import_failed(l: Lang, e: &str) -> String {
    tr!(l, "Import impossible : {e}", "Cannot import: {e}")
}

pub fn target_new(l: Lang, name: &str, label: &str) -> String {
    if label == name {
        tr!(l, "{name} : nouveau", "{name}: new")
    } else {
        tr!(l, "{name} ({label}) : nouveau", "{name} ({label}): new")
    }
}

pub fn target_free(l: Lang, name: &str) -> String {
    tr!(
        l,
        "{name} : remplace le BIOS libre installé par emu-rust",
        "{name}: replaces the free BIOS installed by emu-rust"
    )
}

pub fn target_same(l: Lang, name: &str) -> String {
    tr!(l, "{name} : déjà installé", "{name}: already installed")
}

pub fn target_other(l: Lang, name: &str) -> String {
    tr!(
        l,
        "{name} : un autre fichier existe déjà sous ce nom (conservé sauf si vous choisissez « {} »)",
        "{name}: another file already has this name (kept unless you choose \"{}\")",
        IMPORT_REPLACE.get(l)
    )
}

pub fn import_unknown(l: Lang, md5: &[u8; 16], size: u64) -> String {
    let hex: String = md5.iter().map(|b| format!("{b:02x}")).collect();
    tr!(
        l,
        "Fichier inconnu (md5 {hex}, {} Kio) : il ne correspond à aucun BIOS connu et n'est pas importé.",
        "Unknown file (md5 {hex}, {} KiB): it matches no known BIOS and is not imported.",
        size / 1024
    )
}

pub fn import_unverified_as(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Importer sous {name} (non vérifié)",
        "Import as {name} (not verified)"
    )
}

// ---- « Core par système » (design v3.0 §3.3) ---------------------------------------------------------------

pub const CORE_CHOICE_TITLE: Tr = Tr::new("Core par système", "Core for each system");
pub const BETTER_CORE: Tr = Tr::new(
    "Un core plus adapté à cet ordinateur est conseillé.",
    "A core better suited to this computer is recommended.",
);
pub const TAB_BIOS: Tr = Tr::same("BIOS");
pub const MISSING_BIOS_TITLE: Tr =
    Tr::new("BIOS obligatoires manquants", "Missing required BIOS files");
pub const CORE_NOT_INSTALLED: Tr = Tr::new("non installé", "not installed");

pub fn missing_bios(l: Lang, file: &str, cores: &str) -> String {
    tr!(
        l,
        "{file} : demandé par {cores}",
        "{file}: required by {cores}"
    )
}

/// What sets apart the cores of one system in « Core par système » (design v7.0 §3.5).
pub fn core_choice_hint(core: &str) -> Option<Tr> {
    match core {
        "pcsx_rearmed" => Some(Tr::new("rapide, défaut", "fast, default")),
        "swanstation" => Some(Tr::new("rendu logiciel", "software rendering")),
        "mednafen_psx" => Some(Tr::new("précis, plus lent", "accurate, slower")),
        _ => None,
    }
}

pub fn install_chosen(l: Lang, core: &str) -> String {
    tr!(l, "Installer {core}", "Install {core}")
}

pub fn recommended_on(l: Lang, platforms: &[emu_assets::cores::Platform]) -> Option<String> {
    use emu_assets::cores::Platform;
    let names: Vec<&str> = platforms
        .iter()
        .map(|p| match p {
            Platform::MacosX86_64 => "Mac",
            Platform::WindowsX86_64 => "Windows",
            Platform::LinuxX86_64 => "Linux",
        })
        .collect();
    (!names.is_empty()).then(|| {
        tr!(
            l,
            "recommandé sur {}",
            "recommended on {}",
            names.join(", ")
        )
    })
}

pub fn progress(l: Lang, done: u64, total: Option<u64>) -> String {
    let mib = |n: u64| {
        let n = n as f64 / (1024.0 * 1024.0);
        tr!(l, "{n:.1} Mio", "{n:.1} MiB")
    };
    match total {
        Some(t) if t > 0 => format!("{} / {}", mib(done), mib(t)),
        _ => mib(done),
    }
}

/// Actionable message for a failed operation. What emu-ui does not reword is the English cause of emu-assets.
pub fn error(e: &CoreError) -> Message {
    match e {
        CoreError::Tampered { .. } => Tr::new(
            "Le core a été modifié depuis son installation : il ne sera pas chargé. Réinstaller.",
            "The core was changed since it was installed: it will not be loaded. Reinstall it.",
        )
        .into(),
        CoreError::InUse(_) => Tr::new(
            "Core en cours d'utilisation : quitter la partie d'abord.",
            "This core is in use: quit the game first.",
        )
        .into(),
        CoreError::Busy(_) => Tr::new(
            "Une opération est déjà en cours sur ce core.",
            "An operation is already running on this core.",
        )
        .into(),
        CoreError::NoCatalog => Message::new(|l| {
            tr!(
                l,
                "Pas encore de catalogue : utiliser « {} ».",
                "No catalog yet: use \"{}\".",
                REFRESH.get(l)
            )
        }),
        CoreError::UnsupportedPlatform => Tr::new(
            "Plate-forme non prise en charge par le buildbot : placer le core à la main.",
            "The buildbot does not support this platform: add the core by hand.",
        )
        .into(),
        other => cause(other),
    }
}

/// A cause from another crate: the same English in both languages.
pub fn cause(e: &dyn std::fmt::Display) -> Message {
    Message::same(e.to_string())
}

/// `[cores.preferred]` of `config.toml`: a line that has no effect.
pub fn preferred_unknown_system(l: Lang, system: &str) -> String {
    tr!(
        l,
        "config.toml, [cores.preferred] : système inconnu « {} », ligne ignorée.",
        "config.toml, [cores.preferred]: unknown system \"{}\", line ignored.",
        crate::ui::text::sanitize_core_line(system)
    )
}

pub fn preferred_invalid_core(l: Lang, system: &str, core: &str) -> String {
    tr!(
        l,
        "config.toml, [cores.preferred] : nom de core invalide « {} » pour « {} », ligne ignorée.",
        "config.toml, [cores.preferred]: invalid core name \"{}\" for \"{}\", line ignored.",
        crate::ui::text::sanitize_core_line(core),
        crate::ui::text::sanitize_core_line(system)
    )
}

pub fn op_running(l: Lang, what: Tr) -> String {
    tr!(l, "{} en cours…", "{}…", what.get(l))
}

pub fn queued_waiting(l: Lang, n: usize) -> String {
    match n {
        1 => tr!(
            l,
            "1 installation(s) en attente du catalogue",
            "1 installation waiting for the catalog"
        ),
        n => tr!(
            l,
            "{n} installation(s) en attente du catalogue",
            "{n} installations waiting for the catalog"
        ),
    }
}

/// Launch-time messages (library → core).
pub fn no_core_for_system() -> Tr {
    Tr::new(
        "Aucun core connu pour ce système.",
        "No known core for this system.",
    )
}

/// A custom system whose core wants hardware rendering (planned for 11.0).
pub fn hardware_render(l: Lang, core: &str) -> String {
    tr!(
        l,
        "Le core « {} » demande un rendu matériel (OpenGL ou Vulkan), prévu en 11.0. Il ne peut pas être lancé \
         pour l'instant.",
        "The core \"{}\" needs hardware rendering (OpenGL or Vulkan), planned for 11.0. It cannot be launched for now.",
        crate::ui::text::sanitize_core_line(core)
    )
}

// ---- free BIOS (ADR 0015 §2) -------------------------------------------------------------------------------

pub const BIOS_SECTION: Tr = Tr::new("BIOS et SoundFont libres", "Free BIOS files and SoundFont");
pub const BIOS_VARIANT: Tr = Tr::new("Variante", "Variant");
pub const BIOS_INSTALL: Tr = Tr::new("Installer", "Install");
pub const BIOS_REINSTALL: Tr = Tr::new("Installer cette variante", "Install this variant");
pub const BIOS_REMOVE: Tr = Tr::new("Supprimer", "Delete");
pub const BIOS_REPLACE: Tr = Tr::new(
    "Remplacer le fichier existant…",
    "Replace the existing file…",
);
pub const BIOS_REPLACE_CONFIRM: Tr = Tr::new(
    "Remplacer votre TOS (fichier non installé par emu-rust, ou modifié depuis) ? Votre fichier sera renommé en « \
     .user-<date> », jamais effacé. Confirmer ?",
    "Replace your TOS (a file emu-rust did not install, or changed since)? Your file will be renamed with the \
         suffix \".user-<date>\", never deleted. Confirm?",
);
pub const BIOS_REPLACE_YES: Tr = Tr::new("Oui, remplacer", "Yes, replace");
pub const BIOS_MISSING: Tr = Tr::new("non installé", "not installed");
pub fn bios_modified(l: Lang, file: &str) -> String {
    tr!(
        l,
        "{file} modifié ou remplacé par vous",
        "{file} changed or replaced by you"
    )
}
pub const BIOS_INSTALLED_OK: Tr = Tr::new("BIOS libre installé.", "Free BIOS installed.");
pub const BIOS_REMOVED: Tr = Tr::new("BIOS libre supprimé.", "Free BIOS deleted.");
pub const BIOS_NOT_REMOVED: Tr = Tr::new(
    "Rien à supprimer : le fichier n'a pas été installé par emu-rust ou a été modifié.",
    "Nothing to delete: emu-rust did not install this file, or it was changed.",
);
pub const BIOS_INSTALLING: Tr = Tr::new(
    "Téléchargement du BIOS libre…",
    "Downloading the free BIOS…",
);
pub fn bios_note(l: Lang) -> String {
    tr!(
        l,
        "Téléchargés seulement sur votre demande, vérifiés par empreinte SHA-256. EmuTOS (SourceForge) : la langue \
         fixe aussi la disposition du clavier de la machine (français = AZERTY). GeneralUser GS (GitHub, licence \
         GeneralUser GS v2.0, libre) : musique MIDI des jeux DOS ; les ROM MT-32 se placent avec « {} ».",
        "Downloaded only when you ask, checked with their SHA-256 hash. EmuTOS (SourceForge): the language also sets \
         the keyboard layout of the machine (French = AZERTY). GeneralUser GS (GitHub, GeneralUser GS v2.0 license, \
         free): MIDI music of DOS games; add the MT-32 ROMs with \"{}\".",
        IMPORT_BUTTON.get(l)
    )
}

pub const SOUNDFONT_REPLACE_CONFIRM: Tr = Tr::new(
    "Remplacer le SoundFont existant (fichier non installé par emu-rust, ou modifié depuis) ? Votre fichier sera \
     renommé en « .user-<date> », jamais effacé. Confirmer ?",
    "Replace the existing SoundFont (a file emu-rust did not install, or changed since)? Your file will be \
         renamed with the suffix \".user-<date>\", never deleted. Confirm?",
);
pub const SOUNDFONT_INSTALLING: Tr = Tr::new(
    "Téléchargement du SoundFont (32 Mo)…",
    "Downloading the SoundFont (32 MB)…",
);
pub const SOUNDFONT_INSTALLED_OK: Tr = Tr::new(
    "SoundFont installé : choisissez-le dans « Réglages DOS > MIDI » d'un jeu, ou pour tous les jeux DOS ci-dessous.",
    "SoundFont installed: choose it in \"DOS settings > MIDI\" of a game, or for all DOS games below.",
);
pub const JIFFYDOS_USE_FOR_ALL: Tr = Tr::new(
    "Activer JiffyDOS pour tous les jeux C64",
    "Turn on JiffyDOS for all C64 games",
);
pub const JIFFYDOS_USED_FOR_ALL: Tr = Tr::new(
    "JiffyDOS activé pour tous les jeux C64 (un réglage par jeu reste prioritaire).",
    "JiffyDOS turned on for all C64 games (per-game settings still take priority).",
);
pub const SOUNDFONT_USE_FOR_ALL: Tr =
    Tr::new("Utiliser pour tous les jeux DOS", "Use for all DOS games");
pub const SOUNDFONT_USED_FOR_ALL: Tr = Tr::new(
    "MIDI réglé sur GeneralUser GS pour tous les jeux DOS (un réglage par jeu reste prioritaire).",
    "MIDI set to GeneralUser GS for all DOS games (per-game settings still take priority).",
);

pub fn soundfont_header(l: Lang, name: &str, version: &str, license: &str, file: &str) -> String {
    tr!(
        l,
        "SoundFont {name} {version} ({license}) — musique MIDI des jeux DOS, installé sous {file}",
        "SoundFont {name} {version} ({license}) — MIDI music of DOS games, installed as {file}"
    )
}

pub fn bios_installed(l: Lang, label: &str) -> String {
    tr!(l, "installé : {label}", "installed: {label}")
}

pub fn bios_user_file(l: Lang, file: &str) -> String {
    tr!(
        l,
        "{file} fourni par vous (conservé)",
        "{file} provided by you (kept)"
    )
}

pub fn bios_user_copy(l: Lang, label: &str) -> String {
    tr!(
        l,
        "{label} (copié hors d'emu-rust, conservé)",
        "{label} (copied outside emu-rust, kept)"
    )
}

pub fn bios_unreadable(l: Lang, e: &str) -> String {
    tr!(l, "illisible : {e}", "unreadable: {e}")
}

pub fn bios_header(
    l: Lang,
    name: &str,
    version: &str,
    license: &str,
    system: &str,
    file: &str,
) -> String {
    tr!(
        l,
        "{name} {version} ({license}) — {system}, installé sous {file}",
        "{name} {version} ({license}) — {system}, installed as {file}"
    )
}

pub fn bios_error(l: Lang, e: &emu_assets::bios::BiosError) -> String {
    tr!(l, "Échec : {e}", "Failed: {e}")
}

pub fn bios_offer(l: Lang, name: &str, license: &str, game: &str) -> String {
    tr!(
        l,
        "« {game} » a besoin d'un TOS. Installer {name} ({license}, libre, ~2 Mo depuis SourceForge) ? \
         Sinon, copiez votre propre TOS sous le nom tos.img dans le dossier des BIOS.",
        "\"{game}\" needs a TOS. Install {name} ({license}, free, ~2 MB from SourceForge)? Otherwise, copy your own \
         TOS to the BIOS folder under the name tos.img."
    )
}

/// Licence notice of the ROMs built into a core (design v3.0 §3.5.7, v5.0 §4): text of `cores.toml`, shown as is.
pub fn builtin_notice(l: Lang, notice: &str) -> String {
    tr!(l, "Licence : {notice}", "License: {notice}")
}

/// Log line: the user's preferred core of the Mega CD cannot run a 32X disc.
pub fn not_32x_capable(core: &str) -> String {
    format!(
        "CD 32X: the preferred core \"{core}\" does not emulate the 32X, picodrive is used instead"
    )
}

// ---- Ajouter un système non testé (ADR 0025 §9) -------------------------------------------------------------

pub const ADD_BUTTON: Tr = Tr::new("Ajouter un système non testé…", "Add a custom system…");
pub const ADD_TITLE: Tr = Tr::new("Ajouter un système non testé", "Add a custom system");
pub const ADD_INTRO: Tr = Tr::new(
    "Cores que libretro propose pour des machines qu'emu-rust n'a pas testées. Rien n'est garanti : un \
     avertissement s'affiche au premier lancement de chaque jeu.",
    "Cores that libretro offers for machines emu-rust has not tested. Nothing is guaranteed: a warning is shown \
     the first time each game is launched.",
);
pub const ADD_SHOW_ALL: Tr = Tr::new(
    "Tout afficher (moteurs de jeu, cores expérimentaux)",
    "Show all (game engines, experimental cores)",
);
pub const ADD_NO_MATCH: Tr = Tr::new("Aucun core ne correspond.", "No matching core.");
pub const PRETESTED_MANUAL: Tr = Tr::new("Pré-testé manuellement", "Manually pre-tested");
pub const PRETESTED_AUTOMATIC: Tr =
    Tr::new("Pré-testé automatiquement", "Automatically pre-tested");
pub const ADD_CHOOSE: Tr = Tr::new("Choisir", "Choose");
pub const ADD_BACK: Tr = Tr::new("Retour à la liste", "Back to the list");
pub const ADD_CLOSE: Tr = Tr::new("Fermer", "Close");
pub const ADD_CONFIRM: Tr = Tr::new("Ajouter", "Add");
pub const ADD_CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const ADD_MACHINES: Tr = Tr::new("Machines à ajouter", "Machines to add");
pub const ADD_FIRMWARE: Tr = Tr::new(
    "Fichiers système annoncés par le core",
    "System files declared by the core",
);
pub const ADD_REQUIRED: Tr = Tr::new("requis", "required");
pub const ADD_OPTIONAL: Tr = Tr::new("facultatif", "optional");
pub const ADD_LICENSE: Tr = Tr::new("Licence", "License");
pub const ADD_PROBING: Tr = Tr::new(
    "Lecture des réglages du core…",
    "Reading the settings of the core…",
);
pub const ADD_INSTALLING: Tr = Tr::new("Installation du core…", "Installing the core…");
pub const ADD_WAITING_CATALOG: Tr = Tr::new("En attente du catalogue…", "Waiting for the catalog…");

pub fn add_row_line(l: Lang, license: Option<&str>) -> String {
    match license {
        Some(license) => tr!(
            l,
            "licence {}",
            "license: {}",
            crate::ui::text::sanitize_core_line(license)
        ),
        None => String::new(),
    }
}

pub fn add_no_info(l: Lang) -> String {
    tr!(
        l,
        "Liste vide : « {} » télécharge le catalogue et les fiches des cores.",
        "Empty list: \"{}\" downloads the catalog and the core information.",
        REFRESH.get(l)
    )
}

pub fn add_core_list_unknown(l: Lang) -> String {
    tr!(
        l,
        "La liste des cores n'est pas connue : « {} » la télécharge.",
        "The core list is not known yet: \"{}\" downloads it.",
        REFRESH.get(l)
    )
}

pub fn add_firmware_note(l: Lang) -> String {
    tr!(
        l,
        "Jamais téléchargés : « {} » range les vôtres. Leur absence n'empêche pas le lancement.",
        "Never downloaded: \"{}\" puts yours in place. Games can still be launched without them.",
        IMPORT_BUTTON.get(l)
    )
}

pub const ADD_HARDWARE: Tr = Tr::new(
    "Rendu matériel : prévu en 11.0",
    "Hardware rendering: planned for 11.0",
);
pub const ADD_NO_DISC_FORMAT: Tr = Tr::new(
    "Formats de CD non pris en charge",
    "CD formats not supported",
);
pub const MACHINE_ADDED: Tr = Tr::new("déjà ajouté", "already added");
pub const MACHINE_ADDED_NO_CORE: Tr =
    Tr::new("déjà ajouté, core absent", "already added, core missing");
pub const ADD_INSTALL_CORE: Tr = Tr::new("Installer le core", "Install the core");
pub const ADD_CORE_NOT_OFFERED: Tr = Tr::new(
    "Ce core n'est pas proposé au téléchargement pour cette plateforme.",
    "This core is not offered for download on this platform.",
);
pub const MACHINE_NO_DISC_FORMAT: Tr = Tr::new(
    "formats de CD non pris en charge",
    "CD formats not supported",
);
pub const MACHINE_JOINS_ARCADE: Tr =
    Tr::new("s'ajoute à la machine Arcade", "joins the Arcade machine");
pub const WARN_NO_FILE_CHECK: Tr = Tr::new(
    "emu-rust ne contrôle pas les fichiers de ce core.",
    "emu-rust does not check the files of this core.",
);

pub const WARN_EXPERIMENTAL: Tr = Tr::new("Core expérimental.", "Experimental core.");
pub const COMPUTER_BOX: Tr = Tr::new(
    "C'est un ordinateur (clavier, souris, disquettes)",
    "This is a computer (keyboard, mouse, floppy disks)",
);
pub const NATURE_QUESTION: Tr = Tr::new(
    "Est-ce un ordinateur ou une console ?",
    "Is this a computer or a console?",
);
pub const NATURE_COMPUTER: Tr = Tr::new(
    "Un ordinateur (clavier, souris, disquettes)",
    "A computer (keyboard, mouse, floppy disks)",
);
pub const NATURE_CONSOLE: Tr = Tr::new("Une console", "A console");
pub const WARN_NO_SAVESTATES: Tr = Tr::new(
    "Ce core ne gère pas les états sauvegardés.",
    "This core does not support save states.",
);
pub const WARN_UNVERIFIED: Tr = Tr::new(
    "Contenu non vérifié : emu-rust n'a pas examiné ce core.",
    "Unverified content: emu-rust has not examined this core.",
);

pub const ACCEPT_TITLE: Tr = Tr::new("Contenu non vérifié", "Unverified content");
pub const ACCEPT_YES: Tr = Tr::new("Accepter et continuer", "Accept and continue");

pub fn accept_body(l: Lang, core: &str) -> String {
    tr!(
        l,
        "Le core « {} » n'a pas été examiné par emu-rust ; il peut contenir des fichiers système d'origine dont \
         le statut n'est pas vérifié. Usage personnel uniquement.",
        "emu-rust has not examined the core \"{}\"; it may contain original system files whose status is not \
         verified. Personal use only.",
        crate::ui::text::sanitize_core_line(core)
    )
}

pub fn add_left_out(l: Lang, names: &str) -> String {
    tr!(
        l,
        "Pas ajouté : {}. Le core n'annonce aucun format utilisable pour cette machine.",
        "Not added: {}. The core declares no usable format for this machine.",
        crate::ui::text::sanitize_core_line(names)
    )
}

/// Ends [`add_failed_probe`], like a cause.
pub const ADD_NO_SHEET: Tr = Tr::new("fiche du core introuvable.", "core information not found.");

pub fn add_failed_probe(l: Lang, why: &str) -> String {
    tr!(
        l,
        "Le core n'a pas pu être lu : {} Le système n'est pas ajouté.",
        "The core could not be read: {} The system is not added.",
        sentence(why)
    )
}

pub fn add_install_failed(l: Lang, why: &str) -> String {
    tr!(
        l,
        "L'installation du core a échoué : {} Réessayez ou vérifiez la connexion.",
        "The core could not be installed: {} Try again or check your connection.",
        sentence(why)
    )
}

/// A cause inside a longer text: with a final period, which the causes of the other crates do not have.
fn sentence(why: &str) -> String {
    let why = crate::ui::text::sanitize_core_line(why);
    if why.ends_with(['.', '!', '?', '…']) {
        why
    } else {
        format!("{why}.")
    }
}
