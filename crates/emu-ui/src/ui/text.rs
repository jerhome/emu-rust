//! Every user-facing string of the egui layer, in one place for a future translation.

use emu_runtime::{AudioStatus, JoypadButton};

use crate::game_identity::StateDoubts;
use crate::keyboard::PadStyle;
use winit::keyboard::KeyCode;

use crate::hotkeys::HotkeyAction;
use crate::lang::{Lang, Message, Tr, plural, tr};

pub const MENU_TITLE: &str = "Menu";
pub const RESUME: &str = "Reprendre";
pub const RESET: &str = "Réinitialiser";
pub const SLOT: &str = "Emplacement";
pub const SAVE_STATE: &str = "Sauvegarder l'état";
pub const LOAD_STATE: &str = "Charger l'état";
pub const SLOT_EMPTY: &str = "vide";
pub const HELP: &str = "Aide";
pub const KEYS: Tr = Tr::new("Configuration des touches", "Key bindings");
pub const CORE_OPTIONS: Tr = Tr::new("Options du core", "Core options");
pub const QUIT: &str = "Quitter";
pub const BACK_TO_LIBRARY: &str = "Retour à la bibliothèque";
pub const BACK: Tr = Tr::new("Retour", "Back");
pub const NAV_HINT: Tr = Tr::new(
    "Flèches / Tab : naviguer · Entrée : valider · Échap : retour",
    "Arrow keys / Tab: move · Enter: select · Esc: back",
);

pub const KEYS_PROFILE: Tr = Tr::new("Profil", "Profile");
pub const PROFILE_CORE: Tr = Tr::new("ce core", "this core");
pub const PROFILE_DEFAULT: Tr = Tr::new("défaut (tous les cores)", "default (all cores)");
pub const KEYS_PLAYER: Tr = Tr::new("Manette", "Controller");
pub const KEYS_UNBOUND: Tr = Tr::same("—");
pub const KEYS_RESTORE: Tr = Tr::new(
    "Rétablir la disposition intégrée",
    "Restore the built-in layout",
);
pub const KEYS_HINT: Tr = Tr::new(
    "Entrée sur un bouton puis appuyer sur la touche voulue.",
    "Press Enter on a button, then press the key you want.",
);
pub const KEYS_CLEARED: Tr = Tr::new("Liaison effacée.", "Key removed.");
pub const KEYS_CANCELLED: Tr = Tr::new("Réassignation annulée.", "Reassignment canceled.");
pub const KEYS_RESTORED: Tr = Tr::new(
    "Disposition intégrée rétablie.",
    "Built-in layout restored.",
);

pub const OPTIONS_NONE: Tr = Tr::new("Ce core n'a pas d'options.", "This core has no options.");
pub const OPTIONS_MAIN: Tr = Tr::new("Principales", "Main");
pub const OPTIONS_GENERAL: Tr = Tr::new("Général", "General");
pub const OPTIONS_DEFAULTS: Tr = Tr::new(
    "Rétablir les valeurs par défaut",
    "Restore the default values",
);
pub const OPTIONS_HINT: Tr = Tr::new(
    "Gauche / Droite ou Entrée : changer la valeur (appliquée tout de suite).",
    "Left / Right or Enter: change the value (used at once).",
);

pub const CONFIG_LOCKED: Tr = Tr::new(
    "config.toml est invalide : les changements valent pour cette session mais ne seront pas enregistrés (le fichier \
     n'est pas modifié).",
    "config.toml is invalid: changes apply to this session but will not be saved (the file is left as it is).",
);
pub const UNLOCK: &str = "Remplacer config.toml par les réglages actuels…";
pub const UNLOCK_CONFIRM: &str = "Le fichier invalide sera écrasé. Confirmer ?";
pub const UNLOCK_DONE: &str = "config.toml remplacé par les réglages actuels.";
pub const YES: Tr = Tr::new("Oui, remplacer", "Yes, replace");
pub const NO: Tr = Tr::new("Non", "No");
pub const CONFIG_SAVED: Tr = Tr::new("Configuration enregistrée.", "Configuration saved.");
pub const PAUSED: &str = "Pause";
pub const RESUMED: &str = "Reprise";
pub const FAST_FORWARD_ON: &str = "Avance rapide";
pub const RESET_DONE: &str = "Jeu réinitialisé.";

pub const STATS_TITLE: &str = "Statistiques (F3)";

pub fn menu_hint(key: KeyCode) -> String {
    format!("{} : menu", key_label(Lang::Fr, key))
}

pub fn port_label(l: Lang, port: usize) -> String {
    tr!(l, "Joueur {}", "Player {}", port + 1)
}

pub fn slot_value(slot: u8) -> String {
    slot.to_string()
}

pub fn slot_saved_at(date: &str) -> String {
    format!("sauvegardé le {date} (UTC)")
}

pub fn state_saved(slot: u8) -> String {
    format!("État {slot} sauvegardé.")
}

pub fn state_loaded(l: Lang, slot: u8) -> String {
    tr!(l, "État {slot} chargé.", "State {slot} loaded.")
}

pub fn state_save_failed(slot: u8, e: &dyn std::fmt::Display) -> String {
    format!("Sauvegarde de l'état {slot} impossible : {e}")
}

pub fn state_load_failed(slot: u8, e: &dyn std::fmt::Display) -> String {
    format!("Chargement de l'état {slot} impossible : {e}")
}

pub fn slot_selected(slot: u8, info: Option<&str>) -> String {
    match info {
        Some(date) => format!("Emplacement {slot} ({})", slot_saved_at(date)),
        None => format!("Emplacement {slot} ({SLOT_EMPTY})"),
    }
}

pub fn config_save_failed(l: Lang, e: &dyn std::fmt::Display) -> String {
    tr!(
        l,
        "Configuration non enregistrée : {e}",
        "Configuration not saved: {e}"
    )
}

pub fn option_failed(l: Lang, e: &dyn std::fmt::Display) -> String {
    tr!(l, "Option refusée : {e}", "Option refused: {e}")
}

pub fn keys_capture(l: Lang, style: PadStyle, port: usize, button: JoypadButton) -> String {
    tr!(
        l,
        "Appuyez sur une touche pour « {} {} »… (Échap : annuler, Retour arrière : effacer)",
        "Press a key for \"{} {}\"… (Esc: cancel, Backspace: clear)",
        port_label(l, port),
        style.button_name(l, button)
    )
}

pub fn keys_bound(
    l: Lang,
    style: PadStyle,
    key: KeyCode,
    port: usize,
    button: JoypadButton,
) -> String {
    format!(
        "{} = {} {}.",
        key_label(l, key),
        port_label(l, port),
        style.button_name(l, button)
    )
}

pub fn keys_moved(
    l: Lang,
    style: PadStyle,
    key: KeyCode,
    from: (usize, JoypadButton),
    to: (usize, JoypadButton),
) -> String {
    tr!(
        l,
        "Conflit : {} était liée à {} {} ; elle passe à {} {}.",
        "Conflict: {} was assigned to {} {}; it is now assigned to {} {}.",
        key_label(l, key),
        port_label(l, from.0),
        style.button_name(l, from.1),
        port_label(l, to.0),
        style.button_name(l, to.1)
    )
}

pub fn keys_refused(l: Lang, key: KeyCode, action: HotkeyAction) -> String {
    tr!(
        l,
        "{} est réservée au raccourci « {} » : choisir une autre touche.",
        "{} is reserved for the shortcut \"{}\": choose another key.",
        key_label(l, key),
        hotkey_label(action).get(l)
    )
}

pub const KEYS_REFUSED_MODIFIER: Tr = Tr::new(
    "Ctrl, Alt et Maj/Super gauche-droite sont réservées aux raccourcis : choisir une autre touche.",
    "Ctrl, Alt and left/right Shift/Super are reserved for shortcuts: choose another key.",
);

pub fn stats_audio_status(status: AudioStatus, recoveries: u64) -> String {
    let label = match status {
        AudioStatus::Playing => "Lecture",
        AudioStatus::Recovering => "Reprise en cours",
        AudioStatus::Disabled => "Désactivé",
        _ => "Inconnu",
    };
    format!("Sortie audio : {label} · reprises : {recoveries}")
}

pub fn stats_fps(fps: f64) -> String {
    format!("Images/s : {fps:.1}")
}

pub fn stats_audio(buffered_ms: Option<u128>, target_ms: Option<u128>) -> String {
    match (buffered_ms, target_ms) {
        (Some(b), Some(t)) => format!("Audio en file : {b} ms (consigne {t} ms)"),
        _ => "Audio : désactivé".to_owned(),
    }
}

pub fn stats_xruns(underruns: u64, dropped: u64) -> String {
    format!("Xruns : {underruns} · échantillons jetés : {dropped}")
}

pub fn stats_frame(frame: u64) -> String {
    format!("Image n° {frame}")
}

pub fn hotkey_label(action: HotkeyAction) -> Tr {
    use HotkeyAction as A;
    match action {
        A::Menu => Tr::same("menu"),
        A::TogglePause => Tr::same("pause"),
        A::Reset => Tr::new("réinitialiser", "reset"),
        A::SaveState => Tr::new("sauvegarder l'état", "save state"),
        A::LoadState => Tr::new("charger l'état", "load state"),
        A::PrevSlot => Tr::new("emplacement précédent", "previous slot"),
        A::NextSlot => Tr::new("emplacement suivant", "next slot"),
        A::FastForward => Tr::new("avance rapide", "fast-forward"),
        A::ToggleFullscreen => Tr::new("plein écran", "full screen"),
        A::ToggleStats => Tr::new("statistiques", "statistics"),
        A::ToggleVirtualKeyboard => Tr::new("clavier virtuel", "virtual keyboard"),
        A::ToggleMouseCapture => Tr::new("capture de la souris", "mouse capture"),
        A::ToggleKeyboardMode => Tr::new("clavier / joystick", "keyboard / joystick"),
        A::NextDisk => Tr::new("disquette suivante", "next disk"),
    }
}

/// Readable key name; falls back to the winit name without its `Key` / `Digit` prefix.
pub fn key_label(l: Lang, key: KeyCode) -> String {
    use KeyCode as K;
    let fixed = match key {
        K::ArrowUp => Tr::new("Flèche haut", "Up arrow"),
        K::ArrowDown => Tr::new("Flèche bas", "Down arrow"),
        K::ArrowLeft => Tr::new("Flèche gauche", "Left arrow"),
        K::ArrowRight => Tr::new("Flèche droite", "Right arrow"),
        K::Enter => Tr::new("Entrée", "Enter"),
        K::NumpadEnter => Tr::new("Entrée (pavé num.)", "Enter (numpad)"),
        K::Space => Tr::new("Espace", "Space"),
        K::Backspace => Tr::new("Retour arrière", "Backspace"),
        K::Escape => Tr::new("Échap", "Esc"),
        K::Tab => Tr::same("Tab"),
        K::ShiftLeft => Tr::new("Maj gauche", "Left Shift"),
        K::ShiftRight => Tr::new("Maj droite", "Right Shift"),
        K::ControlLeft => Tr::new("Ctrl gauche", "Left Ctrl"),
        K::ControlRight => Tr::new("Ctrl droite", "Right Ctrl"),
        K::AltLeft => Tr::same("Alt"),
        K::AltRight => Tr::same("Alt Gr"),
        K::Delete => Tr::new("Suppr", "Del"),
        K::Insert => Tr::new("Inser", "Ins"),
        K::PageUp => Tr::new("Page préc.", "Page Up"),
        K::PageDown => Tr::new("Page suiv.", "Page Down"),
        K::Home => Tr::new("Début", "Home"),
        K::End => Tr::new("Fin", "End"),
        _ => {
            let name = format!("{key:?}");
            if let Some(rest) = name.strip_prefix("Numpad") {
                return tr!(l, "{rest} (pavé num.)", "{rest} (numpad)");
            }
            return name
                .strip_prefix("Key")
                .or_else(|| name.strip_prefix("Digit"))
                .map_or_else(|| name.clone(), str::to_owned);
        }
    };
    fixed.get(l).to_owned()
}

/// `YYYY-MM-DD HH:MM` (UTC) from Unix seconds, without a date crate.
pub fn format_unix_utc(secs: u64) -> String {
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        rem / 3_600,
        (rem % 3_600) / 60
    )
}

const MAX_CORE_TEXT: usize = 512;

/// Unicode category Cf (bidi controls, zero-width, BOM...): they can reorder or hide displayed text.
pub(crate) fn is_format_char(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}')
}

/// Text supplied by a core: cut to ~512 bytes (on a char boundary), control characters other than `\n` replaced.
pub fn sanitize_core_text(s: &str) -> String {
    let mut end = s.len().min(MAX_CORE_TEXT);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end]
        .chars()
        .map(|c| {
            if (c.is_control() && c != '\n') || is_format_char(c) {
                '\u{FFFD}'
            } else {
                c
            }
        })
        .collect()
}

/// [`sanitize_core_text`] as one terminal line: newlines, control and format characters (bidi overrides...)
/// become spaces, ends trimmed.
pub fn sanitize_core_line(s: &str) -> String {
    sanitize_core_text(s)
        .chars()
        .map(|c| if c == '\n' || c == '\u{FFFD}' { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The folders left out of every path of a message shown to the user (no absolute path on screen): the data
/// folder, the scanned ROM folders outside it and the system temporary folder (extracted archives, work copies).
pub(crate) struct HiddenFolders(Vec<std::path::PathBuf>);

impl HiddenFolders {
    /// `rom_roots`: the extra scanned folders (`[library] roots`); `<data>/roms` is inside the data folder.
    pub(crate) fn new(data: &std::path::Path, rom_roots: &[std::path::PathBuf]) -> Self {
        #[expect(
            clippy::disallowed_methods,
            reason = "the system temporary folder is one of the folders hidden from messages"
        )]
        let temp = std::env::temp_dir();
        // macOS hands out `/var/...` while the files opened there report `/private/var/...`.
        let canonical = temp.canonicalize().ok().filter(|c| *c != temp);
        Self::with_temp(
            data,
            rom_roots,
            [Some(temp), canonical].into_iter().flatten(),
        )
    }

    pub(crate) fn of(dirs: &crate::DataDirs, config: &crate::config::Config) -> Self {
        Self::new(&dirs.root, &config.library.roots)
    }

    /// [`Self::of`], plus the folders of files named on the command line.
    pub(crate) fn for_files(
        dirs: &crate::DataDirs,
        config: &crate::config::Config,
        files: &[std::path::PathBuf],
    ) -> Self {
        let mut roots = config.library.roots.clone();
        roots.extend(files.iter().filter_map(|f| f.parent()).map(Into::into));
        Self::new(&dirs.root, &roots)
    }

    fn with_temp(
        data: &std::path::Path,
        rom_roots: &[std::path::PathBuf],
        temp: impl IntoIterator<Item = std::path::PathBuf>,
    ) -> Self {
        let data_text = folder_text(data);
        // A ROM folder inside the data folder keeps its place in the path (`roms/...`).
        let outside = rom_roots.iter().filter(|r| {
            !starts_with_text(&folder_text(r), &format!("{data_text}/"), cfg!(windows))
        });
        let mut folders: Vec<_> = std::iter::once(data.to_path_buf())
            .chain(outside.cloned())
            .chain(temp)
            .collect();
        // Nested folders: the longest is cut first, so a folder inside another one is not cut half-way.
        folders.sort_by_key(|f| std::cmp::Reverse(folder_text(f).len()));
        Self(folders)
    }
}

/// A message that may carry text from a core or a child process, shown to the user: one clean line (control and
/// format characters become spaces, see [`sanitize_core_line`]) where the [`HiddenFolders`] are left out of every
/// path, as the tidy report does (a verbatim `\\?\` prefix and the separator kind do not matter).
pub(crate) fn display_message(message: &str, hidden: &HiddenFolders) -> String {
    strip_roots_text(message, &hidden.0, cfg!(windows))
}

/// A path text with `/` separators and neither the verbatim `\\?\` prefix nor its `UNC` form (`//?/UNC/srv` is
/// `//srv`).
fn plain_path_text(s: &str) -> String {
    s.replace('\\', "/")
        .replace("//?/UNC/", "//")
        .replace("//?/", "")
}

/// A folder as [`plain_path_text`], without a trailing separator.
fn folder_text(folder: &std::path::Path) -> String {
    plain_path_text(&folder.to_string_lossy())
        .trim_end_matches('/')
        .to_owned()
}

fn starts_with_text(text: &str, prefix: &str, ignore_case: bool) -> bool {
    if ignore_case {
        text.to_ascii_lowercase()
            .starts_with(&prefix.to_ascii_lowercase())
    } else {
        text.starts_with(prefix)
    }
}

/// [`display_message`] with the case rule given: Windows paths are case-insensitive (drive letter).
fn strip_roots_text(message: &str, roots: &[std::path::PathBuf], ignore_case: bool) -> String {
    let mut line = plain_path_text(&sanitize_core_line(message));
    for root in roots {
        line = cut_prefix(&line, &folder_text(root), ignore_case);
    }
    line
}

/// `line` without any `root/` in it.
fn cut_prefix(line: &str, root: &str, ignore_case: bool) -> String {
    if root.is_empty() {
        return line.to_owned();
    }
    let prefix = format!("{root}/");
    if ignore_case {
        // ASCII lower case keeps every byte position: the cut is made on the original text.
        let (lower, needle) = (line.to_ascii_lowercase(), prefix.to_ascii_lowercase());
        let mut out = String::new();
        let mut at = 0;
        while let Some(i) = lower[at..].find(&needle) {
            out.push_str(&line[at..at + i]);
            at += i + needle.len();
        }
        out.push_str(&line[at..]);
        return out;
    }
    line.replace(&prefix, "")
}

// ---- PC-DOS (design v4.0) ---------------------------------------------------------------------------------

pub const DOS_FIRST_LAUNCH: &str = "Menu DOS : Haut / Bas puis Entrée pour lancer un programme · Droite : le lancer automatiquement la prochaine fois";
pub const DOS_CHANGE_PROGRAM: &str = "Changer de programme de démarrage";
pub const DOS_CHANGE_PROGRAM_DONE: &str =
    "Menu DOS : choisissez le programme (Droite : le lancer automatiquement la prochaine fois)";
pub const DOS_RESET: &str = "Réinitialiser les modifications du jeu…";
pub const DOS_RESET_TITLE: &str = "Réinitialiser les modifications du jeu";
pub const DOS_RESET_CONFIRM: &str = "Les sauvegardes de ce jeu, ses réglages (SETUP), le programme de démarrage \
                                     choisi et les correspondances de la manette seront effacés. Vos fichiers \
                                     d'origine ne sont pas touchés. Le jeu redémarre.";
pub const DOS_RESET_YES: &str = "Oui, tout réinitialiser";
pub const DOS_SOUNDFONT_HINT: Tr = Tr::new(
    "Musique MIDI : installez le SoundFont libre GeneralUser GS (32 Mo) depuis l'écran Cores de la bibliothèque, \
     ou importez des ROM MT-32, puis redémarrez le jeu.",
    "MIDI music: install the free SoundFont GeneralUser GS (32 MB) from the Cores screen of the library, or import \
     MT-32 ROMs, then restart the game.",
);

/// Title of the options `featured_options` puts first (« Réglages DOS »).
pub fn featured_title(l: Lang, system: &str) -> String {
    let short = match system {
        "Amstrad - CPC" => "CPC",
        "Commodore - 64" => "C64",
        "Sega - Mega-CD - Sega CD" => "Mega CD",
        "Nintendo - Game Boy Advance" => "GBA",
        "Sega - 32X" => "32X",
        other => other,
    };
    tr!(l, "Réglages {short}", "{short} settings")
}

pub const DOS_CONF_REFUSED: &str =
    "Les fichiers .conf ne se lancent pas : choisissez le dossier ou l'archive du jeu.";

pub fn dos_folder_refused(core: &str) -> String {
    format!(
        "Le core {core} ne lance pas les dossiers de jeu : choisissez une archive ou une image."
    )
}

pub fn dos_start_invalid(l: Lang, name: &str) -> String {
    tr!(
        l,
        "« {} » n'est pas un programme de la racine du jeu (nom court en .exe, .com ou .bat).",
        "\"{}\" is not a program at the root of the game (short name ending in .exe, .com or .bat).",
        sanitize_core_text(name)
    )
}

pub fn dos_snapshot_failed(e: &emu_runtime::RuntimeError) -> Message {
    use emu_runtime::RuntimeError as E;
    Message::new(|l| match e {
        E::SnapshotTooLarge { limit } => tr!(
            l,
            "Dossier de jeu trop gros pour être préparé (limite : {}).",
            "The game folder is too big to be prepared (limit: {}).",
            format_size(l, *limit)
        ),
        E::SnapshotCancelled => tr!(
            l,
            "Préparation du jeu annulée.",
            "Game preparation canceled."
        ),
        E::UnrepresentableName(p) => tr!(
            l,
            "Nom de fichier impossible à préparer : {}",
            "File name that cannot be prepared: {}",
            sanitize_core_text(&p.display().to_string())
        ),
        E::InvalidStart(s) => dos_start_invalid(l, s),
        other => tr!(
            l,
            "Préparation du jeu impossible : {other}",
            "The game could not be prepared: {other}"
        ),
    })
}

// ---- computer systems (ADR 0015) ---------------------------------------------------------------------------

pub const VKBD_CLOSE: &str = "Fermer";
pub const VKBD_HINT: &str = "Flèches / Tab : choisir · Entrée : taper · Échap : fermer · Shift, Control, \
                             Alternate restent enfoncées jusqu'à la touche suivante";
pub const VKBD: &str = "Clavier virtuel";
pub const DISKS: &str = "Disquettes…";
pub const DISKS_TITLE: &str = "Disquettes";
pub const DISKS_NONE: &str = "Aucune disquette dans la liste.";
pub const DISKS_EMPTY_DRIVE: &str = "Lecteur vide";
pub const DISKS_CURRENT: &str = "dans le lecteur";
pub const DISKS_EJECT: &str = "Éjecter";
pub const DISKS_ADD: &str = "Ajouter une image du même dossier :";
pub const DISKS_RESET: &str = "Réinitialiser les disquettes…";
pub const DISKS_RESET_CONFIRM: &str = "Les copies de travail (avec la progression enregistrée sur les \
                                       disquettes), disquettes ajoutées comprises, ainsi que les disquettes de \
                                       sauvegarde créées par le core, seront effacées et le jeu redémarré depuis \
                                       vos fichiers d'origine, qui ne sont jamais modifiés. Les sauvegardes d'état faites avant \
                                       ne pourront plus être chargées. Confirmer ?";
pub const DISKS_RESET_YES: &str = "Oui, réinitialiser";
pub const DISKS_HINT: &str =
    "Entrée sur une disquette : l'insérer. Raccourci : touche hôte + D (suivante).";
pub const DISKS_UNAVAILABLE: &str = "Ce core ne permet pas de changer de disquette.";
pub const COMPUTER: &str = "Clavier et souris…";
pub const COMPUTER_TITLE: &str = "Clavier et souris";
pub const KEYBOARD_MODE: &str = "Mode du clavier (ce jeu)";
pub const MODE_KEYBOARD: &str = "Clavier (toutes les touches vers la machine)";
pub const MODE_JOYSTICK: &str = "Joystick (ZQSD / flèches, J, K)";
pub const AUTO_CAPTURE: &str = "Capturer la souris au clic (ce jeu)";
pub const ON: &str = "oui";
pub const OFF: &str = "non";
pub const SENSITIVITY: &str = "Sensibilité de la souris (tous les jeux)";
pub const OPTIONS_SCOPE: Tr = Tr::new("Portée des changements", "Changes apply to");
pub const SCOPE_GAME: Tr = Tr::new("ce jeu", "this game");
pub const SCOPE_ALL: Tr = Tr::new("tous les jeux", "all games");
pub const OPTION_GAME_MARK: Tr = Tr::new("(ce jeu)", "(this game)");
pub const RESTART_GAME: Tr = Tr::new(
    "Redémarrer le jeu (options « Requires restarting »)",
    "Restart the game (\"Requires restarting\" options)",
);
pub const MODE_SWITCHED_KEYBOARD: &str = "Mode clavier : toutes les touches vont à la machine.";
pub const MODE_SWITCHED_JOYSTICK: &str =
    "Mode joystick : ZQSD / flèches et J, K pilotent le joystick.";
pub const MOUSE_RELEASED: &str = "Souris libérée.";

// ---- 8-bit computers (CPC, C64; design v5.0 §2.3-§2.5, §4) -------------------------------------------------------

pub const TAPE: &str = "Cassette :";
pub const TAPE_PLAY: &str = "Lecture";
pub const TAPE_STOP: &str = "Arrêt";
pub const TAPE_REWIND: &str = "Rembobiner";
pub const TAPE_PLAYING: &str = "Cassette : lecture";
pub const TAPE_STOPPED: &str = "Cassette : arrêt";
pub const TAPE_REWOUND: &str = "Cassette : rembobinage";
pub const FAST_LOAD_ON: &str = "Chargement accéléré";
pub const FAST_LOAD_OFF: &str = "Chargement terminé : vitesse normale";
pub const FAST_FORWARD_INHIBITED: &str =
    "Avance rapide indisponible pendant le chargement accéléré.";

pub fn joyport_row(port: u8, forced: bool) -> String {
    if forced {
        format!("Port joystick : {port} (fixé par le nom du fichier)")
    } else {
        format!("Port joystick : {port}")
    }
}

pub fn joyport_switched(port: &str) -> String {
    format!("Joystick sur le port {port}")
}

/// Menu row of the pad mode (design v7.0 §2.4).
pub fn pad_mode_row(dualshock: bool) -> String {
    format!("Manette : {}", pad_mode_name(dualshock))
}

fn pad_mode_name(dualshock: bool) -> &'static str {
    if dualshock {
        "DualShock (analogique)"
    } else {
        "Numérique"
    }
}

pub fn pad_mode_switched(dualshock: bool) -> String {
    format!(
        "Manette {} (retenu pour ce jeu)",
        if dualshock {
            "DualShock : sticks analogiques"
        } else {
            "numérique : le stick gauche fait la croix"
        }
    )
}

pub const PAD_MODE_REFUSED: &str =
    "Le core refuse la manette DualShock : manette numérique conservée.";

/// The memory card of this game was copied from another core of the same family (design v7.0 §2.3).
pub fn memory_card_adopted(source: &str) -> String {
    format!("Carte mémoire reprise de {}", sanitize_core_text(source))
}

pub const LAUNCH_COMMAND: Tr = Tr::new("Commande de démarrage…", "Startup command…");
pub const LAUNCH_PROGRAM: Tr = Tr::new("Programme à lancer…", "Program to launch…");
pub const LAUNCH_COMMAND_HINT: Tr = Tr::new(
    "Commande tapée au démarrage, par exemple RUN\"DISC (vide : démarrage automatique du core).",
    "Command typed at startup, for example RUN\"DISC (empty: automatic start by the core).",
);
pub const LAUNCH_PROGRAM_HINT: Tr = Tr::new(
    "Nom du programme de la disquette à lancer, par exemple INTRO (vide : premier programme).",
    "Name of the program on the floppy disk to launch, for example INTRO (empty: first program).",
);
pub const LAUNCH_SAVE: Tr = Tr::new("Enregistrer", "Save");
pub const LAUNCH_SAVED: Tr = Tr::new(
    "Enregistré pour ce jeu : pris en compte au prochain lancement.",
    "Saved for this game: used at the next launch.",
);
pub const LAUNCH_CLEARED: Tr = Tr::new(
    "Commande de démarrage retirée pour ce jeu (prochain lancement).",
    "Startup command removed for this game (next launch).",
);

pub fn launch_row(label: &str, current: Option<&str>) -> String {
    match current {
        Some(t) if !t.is_empty() => format!("{label}  ({t})"),
        _ => label.to_owned(),
    }
}

pub fn launch_ignored(error: &str) -> String {
    format!("Commande de démarrage de ce jeu ignorée : {error}")
}

/// OSD of a launch in joystick mode (design v5.0 §4): how to type on the machine's keyboard.
pub fn joystick_launch_hint(host: KeyCode) -> String {
    format!(
        "Joystick : ZQSD + J / K · {} + J : clavier",
        key_label(Lang::Fr, host)
    )
}
pub const MOUSE_FALLBACK: &str =
    "Souris sans capture (mode de repli) : gardez le pointeur sur l'image.";
pub const STATES_DISKS_WARNING: &str = "Attention : l'état sauvegardé ne contient pas les disquettes ; \
                                        recharger un état après des écritures disque peut être incohérent.";
pub const NO_DISK_CONTROL: Tr = Tr::new(
    "Ce core ne permet pas de changer de disquette.",
    "This core cannot change disks.",
);
pub const GAME_OPTIONS_LOCKED: &str =
    "Options du jeu invalides : fichier conservé, changements non enregistrés.";

pub const GAMEPAD_UNAVAILABLE: &str = "Manettes indisponibles sur ce système : clavier seul.";
pub const GAMEPAD_PAUSED: &str = "Manette déconnectée : jeu en pause.";

pub fn gamepad_unrecognized(name: &str) -> String {
    format!(
        "Manette non reconnue : {}. À configurer après la partie : Réglages > Manette > Configurer.",
        sanitize_core_text(name)
    )
}

/// `port` is 0-based.
pub fn gamepad_connected(name: &str, port: usize) -> String {
    format!(
        "Manette connectée : {} (joueur {})",
        sanitize_core_text(name),
        port + 1
    )
}

pub fn gamepad_disconnected(port: usize) -> String {
    format!("Manette déconnectée (joueur {})", port + 1)
}

pub fn vkbd_title(machine: &str) -> String {
    format!("Clavier {machine}")
}

pub fn host_hint(host: KeyCode) -> String {
    let h = key_label(Lang::Fr, host);
    format!(
        "{h} : menu · {h} + J : clavier / joystick · {h} + K : clavier virtuel · {h} + M : souris"
    )
}

pub fn mouse_captured(host: KeyCode) -> String {
    format!(
        "Souris capturée — {} pour libérer",
        key_label(Lang::Fr, host)
    )
}

/// Disk menu entry: « CD… » for a system of CDs (design v6.0 §3.5).
pub fn disks_menu(disc: bool) -> &'static str {
    if disc { CDS } else { DISKS }
}

pub fn disks_title(disc: bool) -> &'static str {
    if disc { CDS_TITLE } else { DISKS_TITLE }
}

pub fn disks_none(disc: bool) -> &'static str {
    if disc { CDS_NONE } else { DISKS_NONE }
}

pub fn disks_hint(disc: bool) -> &'static str {
    if disc { CDS_HINT } else { DISKS_HINT }
}

pub const CDS: &str = "CD…";
pub const CDS_TITLE: &str = "CD";
pub const CDS_NONE: &str = "Aucun CD dans la liste.";
pub const CDS_HINT: &str = "Entrée sur un CD : l'insérer (« Éjecter » d'abord si le jeu demande d'ouvrir le \
                            lecteur).";

/// [`disk_inserted`], « CD 2/3 : … » for a system of CDs.
pub fn media_inserted(disc: bool, index: u32, total: usize, label: &str) -> String {
    if disc {
        format!("CD {}/{total} : {}", index + 1, sanitize_core_text(label))
    } else {
        disk_inserted(index, total, label)
    }
}

pub fn disk_inserted(index: u32, total: usize, label: &str) -> String {
    format!(
        "Disquette {}/{total} : {}",
        index + 1,
        sanitize_core_text(label)
    )
}

pub fn work_dir_notice(n: &emu_runtime::WorkDirNotice) -> String {
    match n {
        emu_runtime::WorkDirNotice::SourceChanged { previous } => format!(
            "Image source modifiée : nouvelles copies de travail ; l'ancienne progression reste dans {}",
            previous.display()
        ),
        emu_runtime::WorkDirNotice::SameName => {
            "Autre jeu du même nom : copies de travail séparées".to_owned()
        }
    }
}

// ---- built-in file browser (file_picker.rs) ----------------------------------------------------------------

pub const BROWSER_UP: &str = "Dossier parent";
pub const BROWSER_GO: &str = "Aller";
pub const BROWSER_CANCEL: &str = "Annuler";
pub const BROWSER_EMPTY: &str = "Dossier vide.";
pub const BROWSER_LOADING: &str = "Chargement…";
pub const BROWSER_ONLY_HIDDEN: &str = "Aucun fichier visible (fichiers cachés masqués).";
pub const BROWSER_LIST_FAILED: &str = "Lecture du dossier interrompue.";

pub fn browser_truncated(max: usize) -> String {
    format!("{max} premiers éléments affichés")
}
pub const BROWSER_PATH_HINT: &str = "chemin d'un dossier ou d'un fichier";

pub fn browser_filter(extensions: &[String]) -> String {
    format!("Fichiers affichés : .{}", extensions.join(", ."))
}

/// OSD shown when a game starts after the pre-launch firmware check (CLI launch, or library launch after its
/// dialog); `None` when nothing is worth saying.
/// The wanted file is an Amiga Kickstart (texts about AROS), not a console BIOS.
pub fn is_kickstart(wanted: &str) -> bool {
    wanted.to_ascii_lowercase().starts_with("kick")
}

pub fn firmware_launch_notice(d: &crate::launch_firmware::FirmwareDecision) -> Option<Message> {
    use crate::launch_firmware::FirmwareDecision as D;
    if matches!(d, D::Launch) {
        return None;
    }
    let import = |l| {
        tr!(
            l,
            "Importez votre BIOS depuis l'écran « {} » (« {} »).",
            "Import your BIOS from the \"{}\" screen (\"{}\").",
            crate::cores_ui::text::TITLE.get(l),
            crate::cores_ui::text::IMPORT_BUTTON.get(l)
        )
    };
    Some(Message::new(|l| match d {
        D::Launch => String::new(),
        D::FallbackFirstTime { label, wanted, .. } if is_kickstart(wanted) => tr!(
            l,
            "{wanted} absent : {}, compatibilité limitée. {}",
            "{wanted} is missing: {}, limited compatibility. {}",
            l.pick(label),
            import(l)
        ),
        D::FallbackFirstTime {
            label,
            wanted,
            others,
        } => format!(
            "{} {}",
            core_fallback_warning(l, l.pick(label), wanted, others),
            import(l)
        ),
        D::WrongHash { wanted, md5 } => match crate::ps1_bios::wrong_region_text(l, wanted, md5) {
            Some(region) => tr!(
                l,
                "{wanted} : {region}. Le jeu peut ne pas démarrer.",
                "{wanted}: {region}. The game may not start."
            ),
            None => tr!(
                l,
                "{wanted} ne correspond à aucune version connue : le jeu peut ne pas démarrer.",
                "{wanted} matches no known version: the game may not start."
            ),
        },
        D::Missing { wanted } => tr!(
            l,
            "BIOS absent : {wanted}. Le jeu peut ne pas démarrer.",
            "Missing BIOS: {wanted}. The game may not start."
        ),
        D::Unreadable { wanted, error } => tr!(
            l,
            "BIOS illisible ({wanted}) : {error}",
            "Unreadable BIOS ({wanted}): {error}"
        ),
    }))
}

/// Warning of `CoreFallback` for a core that replaces the missing BIOS by its own (design v7.0 §3.5; shown once per
/// game): the wanted file, and the other files of the table already present (`FirmwareCheck::others_present`,
/// e.g. a BIOS of another region). `label` is the core's `builtin_firmware` label.
pub fn core_fallback_warning(
    l: Lang,
    label: &str,
    wanted: &str,
    others_present: &[String],
) -> String {
    let label = match label.trim() {
        "" => String::new(),
        label => format!(" ({label})"),
    };
    let mut text = tr!(
        l,
        "BIOS absent : le core utilise son remplaçant intégré, certains jeux peuvent ne pas fonctionner{label}.",
        "Missing BIOS: the core uses its built-in replacement, some games may not work{label}."
    );
    if !wanted.is_empty() {
        text.push_str(&tr!(
            l,
            " Fichier attendu : {wanted}.",
            " Expected file: {wanted}."
        ));
    }
    if !others_present.is_empty() {
        text.push_str(&tr!(
            l,
            " Présent mais d'une autre région : {}.",
            " Present but from another region: {}.",
            others_present.join(", ")
        ));
    }
    text
}

/// `retro_load_game` refused, with the core's own explanation (design v6.0 §2.1).
pub fn core_rejected(l: Lang, core_error: &str) -> String {
    tr!(
        l,
        "le core a refusé le jeu : {}",
        "the core refused the game: {}",
        sanitize_core_text(core_error)
    )
}

/// Error of a launch, with what to do for the cases the player can fix.
/// A core that stays in memory (dosbox_pure) is reloaded from a private copy (ADR 0022); the copy failed.
pub fn core_copy_failed(l: Lang, path: &std::path::Path, e: &dyn std::fmt::Display) -> String {
    tr!(
        l,
        "Ce core ne peut pas être rechargé dans cette session (copie de {} impossible : {e}). Quittez puis \
         relancez emu-rust.",
        "This core cannot be loaded again in this session ({} could not be copied: {e}). Quit and restart emu-rust.",
        path.display()
    )
}

/// « Réinitialiser les disquettes » refused or failed; said by the library, where the game is not started again.
pub fn reset_failed(title: &str, why: &str) -> String {
    format!(
        "La réinitialisation de « {} » a échoué : {why}",
        sanitize_core_line(title)
    )
}

/// A working copy that cannot be locked, on the command line: the confirmation only exists in the library.
pub const LAUNCH_UNPROTECTED: Tr = Tr::new(
    "la copie de travail du jeu ne peut pas être protégée : ce que le jeu écrit serait \
     perdu en quittant. Lancez ce jeu depuis la bibliothèque, qui propose de jouer \
     quand même.",
    "the working copy of the game cannot be protected: what the game writes would be lost when you quit. Launch this game from the library, which offers to play anyway.",
);

/// The reset stopped after the floppies.
pub fn reset_partly_failed(title: &str, why: &str) -> String {
    format!(
        "Les disquettes de « {} » ont bien été réinitialisées, mais pas la sauvegarde du core : {why}",
        sanitize_core_line(title)
    )
}

/// The command line extracts a CD without asking (design v8.1 §9.3.7).
pub fn disc_extracting(bytes: u64) -> String {
    format!(
        "Extraction du CD dans le cache ({} Mo). La première fois peut être longue.",
        bytes.div_ceil(1_000_000)
    )
}

pub fn disc_over_limit(bytes: u64) -> String {
    format!(
        "Le cache dépassera sa limite : il occupera {} Mo, les autres copies sont à garder.",
        bytes.div_ceil(1_000_000)
    )
}

pub const DISC_32X_OTHER_CORE: &str = "Ce CD demande la 32X, que seul le core picodrive gère : il est lancé avec le \
                                       core demandé.";

/// After the reason of an archive that could not be opened, when floppies were taken out of it before.
pub const REPLACED_ARCHIVE: Tr = Tr::new(
    "Si vous avez remplacé cette archive par une autre, renommez la nouvelle : les \
     disquettes déjà extraites de l'ancienne restent conservées.",
    "If you replaced this archive with another one, rename the new one: the disks already extracted from the old one are kept.",
);

/// Savestates in a « Jouer quand même » session: a state may hold the path of the temporary copies.
pub const STATES_REFUSED: Tr = Tr::new(
    "Partie « Jouer quand même » : pas de sauvegarde d'état, ni à enregistrer ni à charger.",
    "\"Play anyway\" session: states can be neither saved nor loaded.",
);
pub const RESET_UNPROTECTED: Tr = Tr::new(
    "Partie « Jouer quand même » : ses disquettes temporaires ne se réinitialisent pas.",
    "\"Play anyway\" session: its temporary disks cannot be reset.",
);
pub const ADDED_DISKS_NOT_RESTORED: Tr = Tr::new(
    "Disquettes ajoutées absentes : une autre fenêtre utilise leur dossier. \
     Elles sont conservées et reviendront au prochain lancement.",
    "Added disks are missing: another window is using their folder. They are kept and will be back at the next launch.",
);

pub const DOS_7Z_IN_LIST: Tr = Tr::new(
    "ce jeu DOS cite une archive .7z dans une liste de disques, ce que son core ne sait \
     pas lire : lancez l'archive seule, ou décompressez-la.",
    "this DOS game lists a .7z archive among its disks, which its core cannot read: launch the archive on its own, or unpack it.",
);
pub const DOS_7Z_ADDED: Tr = Tr::new(
    "Ce core DOS ne lit pas les .7z : décompressez l'archive avant de l'ajouter.",
    "This DOS core cannot read .7z files: unpack the archive before adding it.",
);
pub const DOS_CACHE_LINK: &str =
    "le dossier from-7z du cache est un lien ou un fichier : rien n'y a été supprimé";

/// « Jeu.7z : why », for a refusal of the command line (no title there).
pub(crate) fn archive_refused(files: &[std::path::PathBuf], why: &Message) -> Message {
    let name = files
        .iter()
        .find(|f| crate::content::has_7z_ext(f))
        .or(files.first())
        .and_then(|f| f.file_name())
        .map(|n| sanitize_core_line(&n.to_string_lossy()))
        .unwrap_or_default();
    Message::new(|l| about_file(l, &name, why.shown(l)))
}

fn about_file(l: Lang, name: &str, why: &str) -> String {
    tr!(l, "{name} : {why}", "{name}: {why}")
}

/// The errors about a file taken out of an archive; `None` for the others.
pub(crate) fn extraction_error(e: &emu_runtime::RuntimeError) -> Option<Message> {
    extraction_reason(Lang::Fr, e)?;
    Some(Message::new(|l| {
        extraction_reason(l, e).unwrap_or_default()
    }))
}

fn extraction_reason(l: Lang, e: &emu_runtime::RuntimeError) -> Option<String> {
    use emu_runtime::RuntimeError as E;
    Some(match e {
        // A read or a write that failed for now; the runtime's own messages of this kind say enough.
        E::Extraction {
            archive,
            source: emu_runtime::ArchiveError::Io(io),
        } if io.get_ref().is_none() => tr!(
            l,
            "{} : lecture ou écriture impossible pour le moment ({io}) : réessayez.",
            "{}: cannot be read or written for now ({io}): try again.",
            sanitize_core_line(archive)
        ),
        E::Extraction { archive, source } => {
            about_file(l, &sanitize_core_line(archive), &source.to_string())
        }
        E::CacheTooSmall {
            archive,
            needed,
            limit,
        } => tr!(
            l,
            "{} : une fois décompressé, ce jeu occupe {}, plus que le cache ({}) : augmentez le cache dans les \
             Réglages.",
            "{}: once unpacked, this game takes {}, more than the cache ({}): make the cache bigger in the Settings.",
            sanitize_core_line(archive),
            in_mb(l, *needed),
            in_mb(l, *limit)
        ),
        E::DiscSheet { archive, reason } => {
            let reason = format!("{}.", sanitize_core_line(reason));
            about_file(l, &sanitize_core_line(archive), &reason)
        }
        E::PreparedFileRefused { name } => tr!(
            l,
            "le core n'accepte pas le fichier sorti de l'archive ({}). Mettez le core à jour ou choisissez-en un autre \
             (écran Cores).",
            "the core does not accept the file taken out of the archive ({}). Update the core or choose another one \
             (Cores screen).",
            sanitize_core_line(name)
        ),
        E::WorkingCopiesInUse { game } => tr!(
            l,
            "copies de travail de « {} » utilisées par une autre fenêtre : réessayez.",
            "another window is using the working copies of \"{}\": try again.",
            sanitize_core_line(game)
        ),
        E::UnprotectedCopy | E::UnprotectedSavedCopy => tr!(
            l,
            "la copie de travail du jeu ne peut pas être protégée : ce que le jeu écrit pourrait être perdu.",
            "the working copy of the game cannot be protected: what the game writes could be lost."
        ),
        _ => return None,
    })
}

/// Why a game could not be extracted, without the folder of the file.
pub(crate) fn preparation_error(e: &emu_runtime::RuntimeError) -> Message {
    runtime_reason(e)
}

/// A runtime error in French, without any folder. The detail of the runtime, in English, goes to the Journal.
pub(crate) fn runtime_reason(e: &emu_runtime::RuntimeError) -> Message {
    if known_reason(Lang::En, e).is_err() {
        tracing::warn!("detail: {}", sanitize_core_line(&e.to_string()));
    }
    Message::new(|l| known_reason(l, e).unwrap_or_else(|vague| vague))
}

/// `Err`: the shown text leaves out the detail, for the Journal only.
fn known_reason(l: Lang, e: &emu_runtime::RuntimeError) -> Result<String, String> {
    use emu_runtime::{LibretroError as L, RuntimeError as E};
    let name = |path: &std::path::Path| {
        path.file_name()
            .map(|n| sanitize_core_line(&n.to_string_lossy()))
            .unwrap_or_default()
    };
    if let Some(shown) = extraction_reason(l, e) {
        return Ok(shown);
    }
    Ok(match e {
        E::Io { path, source } | E::Libretro(L::Io { path, source }) => {
            about_file(l, &name(path), &source.to_string())
        }
        E::DiskFull { path } => tr!(
            l,
            "disque plein pendant l'écriture de {} : libérez de la place puis relancez.",
            "the disk is full, {} could not be written: free some space and try again.",
            name(path)
        ),
        E::DiskInserted => DISKS_INSERTED_REFUSED.get(l).to_owned(),
        E::DiskListFull { .. } => DISKS_LIST_FULL.get(l).to_owned(),
        E::NoDiskControl => NO_DISK_CONTROL.get(l).to_owned(),
        E::UnprotectedSession => RESET_UNPROTECTED.get(l).to_owned(),
        E::InvalidStart(start) => dos_start_invalid(l, start),
        E::SnapshotCancelled => tr!(l, "préparation annulée.", "preparation canceled."),
        E::SnapshotTooLarge { .. } => tr!(
            l,
            "jeu trop gros pour être préparé.",
            "the game is too big to be prepared."
        ),
        E::UnrepresentableName(path) => tr!(
            l,
            "nom de fichier impossible à préparer : {}",
            "file name that cannot be prepared: {}",
            name(path)
        ),
        E::NoContentInArchive(path) => tr!(
            l,
            "{} : aucun fichier de l'archive n'est accepté par le core.",
            "{}: the core accepts no file of the archive.",
            name(path)
        ),
        E::ContentTooLarge { path, size } => tr!(
            l,
            "{} : trop gros ({}).",
            "{}: too big ({}).",
            name(path),
            format_size(l, *size)
        ),
        E::Archive { path, .. } => {
            return Err(tr!(
                l,
                "{} : archive illisible.",
                "{}: unreadable archive.",
                name(path)
            ));
        }
        E::RemovalRefused { path, .. } => {
            return Err(tr!(
                l,
                "suppression de {} refusée : rien n'a été supprimé.",
                "{} may not be deleted: nothing was deleted.",
                name(path)
            ));
        }
        E::InvalidMediaSet(_) => {
            return Err(tr!(
                l,
                "cette liste de disquettes n'est pas utilisable.",
                "this list of disks cannot be used."
            ));
        }
        E::InvalidLaunch(_) => {
            return Err(tr!(
                l,
                "commande de lancement non valide.",
                "invalid start command."
            ));
        }
        E::Libretro(_) => {
            return Err(tr!(
                l,
                "le core a refusé l'opération.",
                "the core refused the operation."
            ));
        }
        _ => {
            return Err(tr!(
                l,
                "erreur inattendue (détail dans le Journal).",
                "unexpected error (details in the Log)."
            ));
        }
    })
}

/// An archive a DOS game cannot be made of (design v8.1 §3.3); `None` for the other errors. The conversion bounds
/// only the depth of the folders.
pub(crate) fn dos_archive_failed(archive: &str, e: &emu_runtime::RuntimeError) -> Option<Message> {
    use emu_runtime::RuntimeError as E;
    let why = match e {
        E::UnrepresentableName(path) => {
            let entry = path.to_string_lossy();
            // As the runtime refuses them; any other refused name is that of another entry.
            let impossible = entry.trim_end_matches('/').split('/').any(|c| {
                matches!(c, "" | "." | "..")
                    || c.contains(|c: char| c.is_control() || c == ':' || c == '\\')
            });
            let entry = sanitize_core_line(&entry);
            Message::new(|l| {
                if impossible {
                    tr!(
                        l,
                        "le fichier « {entry} » a un nom impossible (caractère comme « : »).",
                        "the file \"{entry}\" has an impossible name (a character such as \":\")."
                    )
                } else {
                    tr!(
                        l,
                        "le fichier « {entry} » a le même nom qu'un autre, aux majuscules près.",
                        "the file \"{entry}\" has the same name as another one, but for the capitals."
                    )
                }
            })
        }
        E::SnapshotTooLarge { limit } => Message::new(|l| {
            tr!(
                l,
                "dossiers imbriqués trop profondément ({limit} niveaux au plus).",
                "folders nested too deep (at most {limit} levels)."
            )
        }),
        _ => return None,
    };
    let archive = sanitize_core_line(archive);
    Some(Message::new(|l| {
        let why = why.shown(l);
        tr!(
            l,
            "{archive} : {why} Rien n'a été converti.",
            "{archive}: {why} Nothing was converted."
        )
    }))
}

pub fn launch_error(e: &crate::UiError) -> Message {
    use crate::UiError as U;
    use emu_runtime::{LibretroError as L, RuntimeError as E};
    if let Some(core_error) = e.core_error() {
        return Message::new(|l| core_rejected(l, core_error));
    }
    match e {
        U::Content(message) => message.clone(),
        U::Runtime(e) if extraction_error(e).is_some() => preparation_error(e),
        U::Runtime(E::DiskFull { path }) => Message::new(|l| {
            tr!(
                l,
                "Disque plein : la copie de travail ({}) n'a pas pu être écrite. Libérez de la place puis relancez.",
                "The disk is full: the working copy ({}) could not be written. Free some space and try again.",
                path.display()
            )
        }),
        U::Runtime(E::DiskListFull { .. }) => DISKS_LIST_FULL.into(),
        U::Runtime(E::Libretro(L::CoreCopy { path, source })) => {
            Message::new(|l| core_copy_failed(l, path, source))
        }
        other => other.to_string().into(),
    }
}

pub fn disk_failed(e: &dyn std::fmt::Display) -> String {
    format!("Changement de disquette impossible : {e}")
}

pub fn disk_added(label: &str) -> String {
    format!("Disquette ajoutée : {}", sanitize_core_text(label))
}

pub fn game_options_failed(e: &dyn std::fmt::Display) -> String {
    format!("Options du jeu non enregistrées : {e}")
}

pub fn sensitivity_value(v: f32) -> String {
    format!("{v:.1}")
}

pub fn host_key_line(host: KeyCode) -> String {
    format!(
        "Touche hôte : {} ([hotkeys] host_key dans config.toml ; Cmd droit = SuperRight)",
        key_label(Lang::Fr, host)
    )
}

// ---- game identity, added disks (2.1, design v2.1-identite-disques) ---------------------------------------------

pub const IDENTITY_FALLBACK: &str = "Registre des jeux inutilisable : sauvegardes nommées comme en 2.0 pour cette \
                                     session (le registre n'est pas modifié).";

/// Banner of the launch that separated a homonym, or found the registry unusable.
pub fn identity_notice(notice: &emu_runtime::IdentityNotice, base: &str, core_id: &str) -> String {
    match notice {
        emu_runtime::IdentityNotice::Homonym {
            first,
            sram_copied,
            legacy_states,
        } => {
            let base = sanitize_core_text(base);
            // An empty `first`: the game that keeps the bare name is not known (registry entry without path).
            let first = (!first.as_os_str().is_empty())
                .then(|| sanitize_core_text(&first.display().to_string()));
            let mut msg = match &first {
                Some(_) => format!(
                    "Deux jeux portent le même nom « {base} » : leurs sauvegardes sont maintenant séparées."
                ),
                None => format!(
                    "Un autre jeu porte déjà le nom « {base} » : les sauvegardes de celui-ci sont séparées \
                     (nom « {base} » suivi d'un numéro)."
                ),
            };
            if *sram_copied {
                msg.push_str(" La sauvegarde du jeu a été copiée pour celui-ci.");
            }
            if *legacy_states {
                let owner = first.map_or_else(|| "l'autre jeu".to_owned(), |first| first.clone());
                msg.push_str(&format!(
                    " Les états antérieurs ne sont pas copiés : ils restent attachés à {owner} \
                     (states/{core_id}/{base}.state*)."
                ));
            }
            msg
        }
        emu_runtime::IdentityNotice::RegistryUnusable => IDENTITY_FALLBACK.to_owned(),
    }
}

pub fn options_inherited(base: &str) -> String {
    format!(
        "Options du jeu reprises de « {} » (même nom).",
        sanitize_core_text(base)
    )
}

pub const STATE_CONFIRM_TITLE: &str = "Charger cet état ?";
pub const STATE_OTHER_CONTENT_DISKS: &str = "Cet état peut venir d'un autre fichier du même nom : le charger peut \
                                             modifier les disquettes de ce jeu.";
pub const STATE_OTHER_CONTENT: &str = "Cet état peut venir d'un autre fichier du même nom.";
pub const STATE_LOAD_YES: &str = "Oui, charger";
/// Made before 8.1 by a core that writes to the paths kept in the state (ADR 0027).
pub const STATE_OTHER_DISKS: &str = "Cet état a été fait avant la version 8.1 : le charger peut faire écrire le jeu \
                                     sur d'autres disquettes que celles de la partie, même celles d'un autre jeu.";

fn state_doubts(doubts: StateDoubts, has_disks: bool) -> String {
    let content = doubts.other_content.then_some(if has_disks {
        STATE_OTHER_CONTENT_DISKS
    } else {
        STATE_OTHER_CONTENT
    });
    let disks = doubts.other_disks.then_some(STATE_OTHER_DISKS);
    let said: Vec<&str> = content.into_iter().chain(disks).collect();
    said.join(" ")
}

pub fn state_confirm(confirm: &super::ConfirmLoad) -> String {
    let why = state_doubts(confirm.doubts, confirm.has_disks);
    format!("État {} : {why}", confirm.slot)
}

/// No menu to ask in: the state is not loaded.
pub fn state_unconfirmed(doubts: StateDoubts) -> String {
    let why = state_doubts(doubts, false);
    format!("{why} Chargement annulé (menu indisponible pour confirmer).")
}

pub const DISKS_ADDED: &str = "Disquettes ajoutées (Entrée : retirer…) :";
pub const DISKS_FORGET: &str = "Retirer de la liste (la copie est gardée)";
pub const DISKS_FORGET_DELETE: &str = "Retirer et supprimer la copie…";
pub const DISKS_FORGET_DELETE_YES: &str = "Oui, supprimer la copie";
pub const CANCEL: &str = "Annuler";
pub const DISKS_INSERTED_REFUSED: Tr = Tr::new(
    "Cette disquette est dans le lecteur : éjectez-la d'abord pour la retirer.",
    "This disk is in the drive: eject it before removing it.",
);
pub const DISKS_LIST_FULL: Tr = Tr::new(
    "Liste pleine : retirez d'abord une disquette ajoutée.",
    "The list is full: remove an added disk first.",
);
pub const DISKS_CLEAN: &str = "Nettoyer les copies…";
pub const DISKS_CLEAN_TITLE: &str = "Copies non utilisées";
pub const DISKS_CLEAN_INTRO: &str = "Fichiers du dossier des copies que rien n'utilise (anciennes versions, \
                                     disquettes oubliées). Une copie peut contenir une disquette de \
                                     sauvegarde : rien n'est supprimé sans votre choix.";
pub const DISKS_CLEAN_NONE: &str = "Aucune copie inutilisée.";
pub const DISKS_ADOPT: &str = "Reprendre";
pub const DISKS_CLEAN_YES: &str = "Oui, supprimer";
pub const STALE_PLAYLIST: &str = "ancienne liste .m3u";

/// Millions of bytes, rounded up: the unit of the setting `[library] archive_cache_mb`.
fn in_mb(l: Lang, bytes: u64) -> String {
    let millions = bytes.div_ceil(1_000_000);
    tr!(l, "{millions} Mo", "{millions} MB")
}

/// `1,4 Mo`, `720 Ko`, `12 octets`; `1.4 MB`, `720 KB`, `12 bytes`.
pub fn format_size(l: Lang, bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if bytes >= MB {
        let tenths = (u128::from(bytes) * 10 + u128::from(MB) / 2) / u128::from(MB);
        let (whole, tenth) = (tenths / 10, tenths % 10);
        tr!(l, "{whole},{tenth} Mo", "{whole}.{tenth} MB")
    } else if bytes >= KB {
        tr!(l, "{} Ko", "{} KB", bytes.div_ceil(KB))
    } else {
        tr!(l, "{bytes} octets", "{bytes} bytes")
    }
}

fn format_time(t: Option<std::time::SystemTime>) -> String {
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(
            || "date inconnue".to_owned(),
            |d| format!("{} UTC", format_unix_utc(d.as_secs())),
        )
}

/// Row of an added disk: name, size, and whether its source file is gone (the progress is in the copy).
pub fn added_disk_label(name: &str, size: u64, source_missing: bool, inserted: bool) -> String {
    let mut label = format!(
        "{} — {}",
        sanitize_core_text(name),
        format_size(Lang::Fr, size)
    );
    if source_missing {
        label.push_str(" — fichier d'origine absent");
    }
    if inserted {
        label.push_str(&format!(" ({DISKS_CURRENT})"));
    }
    label
}

pub fn forget_title(name: &str) -> String {
    format!("Disquette ajoutée : {}", sanitize_core_text(name))
}

pub fn forget_delete_confirm(
    name: &str,
    size: u64,
    modified: Option<std::time::SystemTime>,
) -> String {
    format!(
        "Supprimer définitivement la copie {} ({}, modifiée le {}) ? La progression enregistrée sur cette \
         disquette sera perdue ; votre fichier d'origine n'est pas touché.",
        sanitize_core_text(name),
        format_size(Lang::Fr, size),
        format_time(modified)
    )
}

pub fn disk_forgotten(name: &str) -> String {
    format!(
        "Disquette retirée de la liste : {}",
        sanitize_core_text(name)
    )
}

pub fn disk_copy_deleted(name: &str) -> String {
    format!(
        "Disquette retirée, copie supprimée : {}",
        sanitize_core_text(name)
    )
}

pub fn disk_adopted(name: &str) -> String {
    format!("Copie reprise dans la liste : {}", sanitize_core_text(name))
}

pub fn orphan_label(
    name: &str,
    stale_playlist: bool,
    size: u64,
    modified: Option<std::time::SystemTime>,
) -> String {
    let kind = if stale_playlist {
        format!(" ({STALE_PLAYLIST})")
    } else {
        String::new()
    };
    format!(
        "{}{kind} — {} — {}",
        sanitize_core_text(name),
        format_size(Lang::Fr, size),
        format_time(modified)
    )
}

pub fn clean_delete_button(count: usize) -> String {
    format!("Supprimer la sélection ({count})…")
}

pub fn clean_confirm(count: usize, bytes: u64) -> String {
    format!(
        "Supprimer définitivement {count} fichier(s) ({}) ? Une copie peut contenir une disquette de sauvegarde.",
        format_size(Lang::Fr, bytes)
    )
}

pub fn copies_removed(count: usize, bytes: u64) -> String {
    format!(
        "{count} fichier(s) supprimé(s) ({} libérés).",
        format_size(Lang::Fr, bytes)
    )
}

pub fn clean_failed(e: &dyn std::fmt::Display) -> String {
    format!("Nettoyage impossible : {e}")
}

/// Disk operation error, with the actions the player can take for the known cases.
pub fn disk_error(e: &emu_runtime::RuntimeError) -> String {
    use emu_runtime::RuntimeError as E;
    match e {
        E::DiskInserted => DISKS_INSERTED_REFUSED.get(Lang::Fr).to_owned(),
        E::DiskListFull { .. } => DISKS_LIST_FULL.get(Lang::Fr).to_owned(),
        E::DiskFull { path } => format!(
            "Disque plein : {} n'a pas pu être écrit (copie partielle supprimée).",
            path.file_name()
                .map(|n| sanitize_core_line(&n.to_string_lossy()))
                .unwrap_or_default()
        ),
        other => disk_failed(&runtime_reason(other).shown(Lang::Fr)),
    }
}

// ---- Footer, « Journal » and copyable messages (ADR 0023 §1, §3) ----------------------------------------------

pub const LOG_BUTTON: Tr = Tr::new("Journal", "Log");
pub const LOG_TITLE: &str = "Journal";
pub const LOG_FILTER_ERRORS: &str = "Erreurs";
pub const LOG_FILTER_WARNINGS: &str = "Avertissements";
pub const LOG_FILTER_ALL: &str = "Tout";
pub const LOG_OPEN_FOLDER: &str = "Ouvrir le dossier des journaux";
pub const LOG_EMPTY: &str = "Aucun message pour ce filtre.";
pub const LOG_FILE_IN_USE: &str =
    "fichier journal utilisé par une autre instance : cette session n'est pas enregistrée";
pub const LOG_HINT: &str = "PgUp / PgDn : défiler · Échap : retour";
pub const RECENT_MESSAGES: &str = "Derniers messages";
pub const COPY: Tr = Tr::new("Copier", "Copy");
/// « Ranger les ROMs… » report: the whole report as plain text.
pub const COPY_REPORT: Tr = Tr::new("Copier le rapport", "Copy the report");
pub const COPIED: Tr = Tr::new("Copié", "Copied");
pub const LOG_COPY_ALL: &str = "Copier le journal";

/// Footer line: `emu-rust <version> — dev by claude@jerhome`.
pub fn footer_credit(version: &str, credit: &str) -> String {
    format!("emu-rust {version} — {credit}")
}

/// Label of the footer button: the unread errors and warnings, when there are some.
pub(crate) fn log_button_label(l: Lang, errors: u32, warnings: u32) -> String {
    let button = LOG_BUTTON.get(l);
    let s = |n: u32| plural(l, n.into());
    let errors_text = tr!(l, "{errors} erreur{}", "{errors} error{}", s(errors));
    let warnings_text = tr!(
        l,
        "{warnings} avertissement{}",
        "{warnings} warning{}",
        s(warnings)
    );
    match (errors, warnings) {
        (0, 0) => button.to_owned(),
        (_, 0) => format!("{button} ({errors_text})"),
        (0, _) => format!("{button} ({warnings_text})"),
        _ => format!("{button} ({errors_text}, {warnings_text})"),
    }
}

/// Where the log folder is when it cannot be opened (container, no file manager).
pub fn log_folder_path(path: &str) -> String {
    format!("Dossier des journaux : {path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_displayed_message_is_one_clean_line_without_the_data_folder() {
        let root = std::path::Path::new("/data/emu");
        let shown = display_message(
            "cannot open /data/emu/cores/x.so:\nbad\u{202E}elf",
            &data_only(root),
        );
        assert_eq!(shown, "cannot open cores/x.so: bad elf");
    }

    #[test]
    fn the_data_folder_is_left_out_whatever_the_separator_or_the_verbatim_prefix() {
        let root = std::path::Path::new(r"\\?\C:\Users\me\emu");
        let shown = strip_roots_text(
            r"load C:\Users\me\emu\cores\x.dll failed",
            &[root.to_path_buf()],
            true,
        );
        assert_eq!(shown, "load cores/x.dll failed");
    }

    #[test]
    fn a_case_insensitive_cut_never_panics_on_characters_that_change_length() {
        // `to_lowercase` turns U+0130 into two characters and U+212A (Kelvin) into one shorter one.
        let root = std::path::Path::new(r"C:\emu");
        let shown = strip_roots_text(
            "\u{130}\u{130}\u{212A} c:/EMU/cores/x",
            &[root.to_path_buf()],
            true,
        );
        assert_eq!(shown, "\u{130}\u{130}\u{212A} cores/x");
    }

    #[test]
    fn a_unc_root_is_left_out_verbatim_or_not() {
        for (root, line) in [
            (
                r"\\?\UNC\srv\share\emu",
                r"\\?\UNC\srv\share\emu\cores\x.dll",
            ),
            (r"\\srv\share\emu", r"\\srv\share\emu\cores\x.dll"),
            (r"\\?\UNC\srv\share\emu", r"\\srv\share\emu\cores\x.dll"),
            (r"\\srv\share\emu", r"\\?\UNC\srv\share\emu\cores\x.dll"),
        ] {
            let root = std::path::Path::new(root);
            for ignore_case in [false, true] {
                let shown = strip_roots_text(
                    &format!("load {line} failed"),
                    &[root.to_path_buf()],
                    ignore_case,
                );
                assert_eq!(shown, "load cores/x.dll failed", "{root:?} {line}");
            }
        }
    }

    #[test]
    fn another_folder_is_kept_as_it_is() {
        let root = std::path::Path::new("/data/emu");
        assert_eq!(
            display_message("see /other/x", &data_only(root)),
            "see /other/x"
        );
    }

    fn data_only(root: &std::path::Path) -> HiddenFolders {
        HiddenFolders::with_temp(root, &[], Vec::new())
    }

    #[test]
    fn the_rom_folders_outside_the_data_and_the_temporary_folder_are_left_out() {
        let data = std::path::Path::new("/data/emu");
        let roms = [
            std::path::PathBuf::from("/media/roms"),
            data.join("my-roms"),
        ];
        let hidden = HiddenFolders::with_temp(data, &roms, [std::path::PathBuf::from("/tmp")]);
        let shown = strip_roots_text(
            "a /media/roms/x.zip b /data/emu/my-roms/y.zip c /tmp/emu-rust-content-1/z.lnx",
            &hidden.0,
            false,
        );
        assert_eq!(shown, "a x.zip b my-roms/y.zip c emu-rust-content-1/z.lnx");
    }

    #[test]
    fn a_data_folder_inside_the_temporary_folder_keeps_its_relative_paths() {
        let data = std::path::Path::new("/tmp/emu");
        let hidden = HiddenFolders::with_temp(data, &[], [std::path::PathBuf::from("/tmp")]);
        let shown = strip_roots_text("see /tmp/emu/cores/x.so", &hidden.0, false);
        assert_eq!(shown, "see cores/x.so");
    }

    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the test is about the real system temporary folder"
    )]
    fn the_real_temporary_folder_is_left_out() {
        let file = std::env::temp_dir()
            .join("emu-rust-content-1")
            .join("z.lnx");
        let hidden = HiddenFolders::new(std::path::Path::new("emu-data-root"), &[]);
        let shown = display_message(&format!("open {}", file.display()), &hidden);
        assert_eq!(shown, "open emu-rust-content-1/z.lnx");
    }

    /// The default egui fonts have no arrows nor geometric symbols: they would show as empty squares. Every text
    /// module, the manual and the wizard are checked (comments skipped).
    #[test]
    fn texts_avoid_glyphs_missing_from_the_font() {
        let sources = [
            ("ui/text.rs", include_str!("text.rs")),
            ("library/text.rs", include_str!("../library/text.rs")),
            (
                "library/wizard/text.rs",
                include_str!("../library/wizard/text.rs"),
            ),
            ("cores_ui/text.rs", include_str!("../cores_ui/text.rs")),
            (
                "library/tidy/text.rs",
                include_str!("../library/tidy/text.rs"),
            ),
            ("bios_import.rs", include_str!("../bios_import.rs")),
            ("ps1_bios.rs", include_str!("../ps1_bios.rs")),
            ("docs/manuel.md", include_str!("../../../../docs/manuel.md")),
            (
                "docs/manuel.en.md",
                include_str!("../../../../docs/manuel.en.md"),
            ),
        ];
        for (name, src) in sources {
            for (n, line) in src.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                if let Some(c) = line.chars().find(|c| {
                    matches!(*c, '\u{2190}'..='\u{21FF}' | '\u{25A0}'..='\u{25FF}' | '\u{2700}'..='\u{27BF}')
                }) {
                    panic!(
                        "{name}:{}: glyph {c:?} is missing from the default font",
                        n + 1
                    );
                }
            }
        }
    }

    #[test]
    fn core_text_drops_format_characters() {
        let out = sanitize_core_text("a\u{202E}b\u{200B}c\u{FEFF}d\u{2066}e\u{061C}");
        assert!(out.chars().all(|c| !is_format_char(c)));
        assert_eq!(out.chars().filter(|c| *c == '\u{FFFD}').count(), 5);
    }

    #[test]
    fn core_text_is_bounded_and_clean() {
        let long = "é".repeat(400);
        let out = sanitize_core_text(&long);
        assert!(out.len() <= MAX_CORE_TEXT && out.chars().all(|c| c == 'é'));
        assert_eq!(
            sanitize_core_text("a\u{1b}[31mb\nc\0"),
            "a\u{FFFD}[31mb\nc\u{FFFD}"
        );
    }

    #[test]
    fn dates() {
        assert_eq!(format_unix_utc(0), "1970-01-01 00:00");
        assert_eq!(format_unix_utc(951_782_400), "2000-02-29 00:00");
        assert_eq!(format_unix_utc(1_795_100_400), "2026-11-19 15:00");
    }

    #[test]
    fn sizes() {
        let sizes = |n| Lang::ALL.map(|l| format_size(l, n));
        assert_eq!(sizes(12), ["12 octets", "12 bytes"]);
        assert_eq!(sizes(737_280), ["720 Ko", "720 KB"]);
        assert_eq!(sizes(1_474_560), ["1,4 Mo", "1.4 MB"]);
    }

    #[test]
    fn disk_errors_tell_what_to_do() {
        let full = emu_runtime::RuntimeError::DiskListFull {
            max: emu_runtime::MAX_MEDIA_IMAGES,
        };
        assert_eq!(disk_error(&full), DISKS_LIST_FULL.get(Lang::Fr));
        assert_eq!(
            disk_error(&emu_runtime::RuntimeError::DiskInserted),
            DISKS_INSERTED_REFUSED.get(Lang::Fr)
        );
        let other = emu_runtime::RuntimeError::InvalidMediaSet("other".into());
        assert!(disk_error(&other).starts_with("Changement de disquette impossible"));
    }

    #[test]
    fn identity_banners() {
        use emu_runtime::IdentityNotice;
        let homonym = IdentityNotice::Homonym {
            first: "/jeux/a/Game.st".into(),
            sram_copied: true,
            legacy_states: true,
        };
        let msg = identity_notice(&homonym, "Game", "hatari");
        assert!(
            msg.contains("Deux jeux portent le même nom « Game »"),
            "{msg}"
        );
        assert!(msg.contains("copiée"), "{msg}");
        assert!(msg.contains("ne sont pas copiés") && msg.contains("/jeux/a/Game.st"));
        assert!(msg.contains("states/hatari/Game.state*"), "{msg}");
        let plain = IdentityNotice::Homonym {
            first: "/x".into(),
            sram_copied: false,
            legacy_states: false,
        };
        let msg = identity_notice(&plain, "Game", "hatari");
        assert!(!msg.contains("copiée") && !msg.contains("états"), "{msg}");
        let unknown = IdentityNotice::Homonym {
            first: std::path::PathBuf::new(),
            sram_copied: false,
            legacy_states: true,
        };
        let msg = identity_notice(&unknown, "Game", "hatari");
        assert!(
            msg.starts_with("Un autre jeu porte déjà le nom « Game »"),
            "{msg}"
        );
        assert!(
            msg.contains("attachés à l'autre jeu (states/hatari/Game.state*)"),
            "{msg}"
        );
        assert_eq!(
            identity_notice(&IdentityNotice::RegistryUnusable, "G", "c"),
            IDENTITY_FALLBACK
        );
    }

    #[test]
    fn key_labels() {
        let labels = |key| Lang::ALL.map(|l| key_label(l, key));
        assert_eq!(labels(KeyCode::KeyZ), ["Z", "Z"]);
        assert_eq!(labels(KeyCode::Digit3), ["3", "3"]);
        assert_eq!(labels(KeyCode::F2), ["F2", "F2"]);
        assert_eq!(labels(KeyCode::Numpad4), ["4 (pavé num.)", "4 (numpad)"]);
        assert_eq!(labels(KeyCode::ArrowUp), ["Flèche haut", "Up arrow"]);
        assert_eq!(labels(KeyCode::Escape), ["Échap", "Esc"]);
    }

    #[test]
    fn a_cache_too_small_is_explained_in_french_and_clean() {
        let e = emu_runtime::RuntimeError::CacheTooSmall {
            archive: "Ke\u{202E}en\n.7z".to_owned(),
            needed: 3_221_225_473,
            limit: 2_000_000_000,
        };
        let error = preparation_error(&e);
        let shown = error.shown(Lang::Fr);
        assert!(shown.starts_with("Ke en .7z : "), "{shown}");
        assert!(
            shown.contains("augmentez le cache dans les Réglages"),
            "{shown}"
        );
        // The figure of the settings, which are in Mo too.
        assert!(
            shown.contains("occupe 3222 Mo, plus que le cache (2000 Mo)"),
            "{shown}"
        );
        let english = error.shown(Lang::En);
        assert!(
            english.contains("takes 3222 MB, more than the cache (2000 MB)"),
            "{english}"
        );
        assert_eq!(extraction_error(&e), Some(error));
    }

    #[test]
    fn a_message_of_the_runtime_in_french_is_kept_as_is() {
        let e = emu_runtime::RuntimeError::Extraction {
            archive: "a.7z".to_owned(),
            source: emu_runtime::ArchiveError::Io(std::io::Error::other(
                "un dossier occupe la place",
            )),
        };
        assert_eq!(
            preparation_error(&e).shown(Lang::Fr),
            "a.7z : un dossier occupe la place"
        );
    }

    #[test]
    fn disk_and_preparation_errors_are_in_french() {
        use emu_runtime::RuntimeError as E;
        let path = || std::path::PathBuf::from("/x/Jeu.st");
        let errors = [
            E::UnprotectedCopy,
            E::UnprotectedSavedCopy,
            E::WorkingCopiesInUse { game: "Jeu".into() },
            E::UnprotectedSession,
            E::NoDiskControl,
            E::DiskInserted,
            E::DiskListFull { max: 8 },
            E::InvalidMediaSet("not a working-copy folder".into()),
            E::InvalidLaunch("line break".into()),
            E::InvalidStart("x".into()),
            E::RemovalRefused {
                path: path(),
                reason: "not a regular file".into(),
            },
            E::NoContentInArchive(path()),
            E::Archive {
                path: path(),
                message: "invalid Zip archive".into(),
            },
            E::ContentTooLarge {
                path: path(),
                size: 5,
            },
            E::SnapshotTooLarge { limit: 16 },
            E::SnapshotCancelled,
            E::UnrepresentableName(path()),
            E::Libretro(emu_runtime::LibretroError::NoGame),
            E::Gl("shader".into()),
        ];
        for e in errors {
            let english = e.to_string();
            for shown in [
                disk_error(&e),
                preparation_error(&e).shown(Lang::Fr).to_owned(),
                clean_failed(&runtime_reason(&e).shown(Lang::Fr)),
            ] {
                assert!(!shown.contains(&english), "{shown}");
                let detail = ["not a ", "line break", "invalid ", "shader"];
                assert!(!detail.iter().any(|d| shown.contains(d)), "{shown}");
                assert!(!shown.contains("/x/"), "{shown}");
            }
        }
    }

    #[test]
    fn copies_used_by_another_window_are_said_in_french_and_clean() {
        let e = emu_runtime::RuntimeError::WorkingCopiesInUse {
            game: "Ga\u{202E}me\n2".to_owned(),
        };
        let expected =
            "copies de travail de « Ga me 2 » utilisées par une autre fenêtre : réessayez.";
        assert_eq!(preparation_error(&e).shown(Lang::Fr), expected);
        assert_eq!(extraction_error(&e), Some(preparation_error(&e)));
    }

    #[test]
    fn core_fallback_warning_text() {
        let t = core_fallback_warning(Lang::Fr, "HLE", "scph5501.bin", &[]);
        assert!(t.starts_with("BIOS absent : le core utilise son remplaçant intégré"));
        assert!(t.contains("scph5501.bin") && t.contains("(HLE)") && !t.contains("région"));
        let t = core_fallback_warning(Lang::Fr, "", "scph5501.bin", &["scph5502.bin".into()]);
        assert!(t.contains("scph5502.bin") && !t.contains("()"));
    }

    /// 7.0: the OSD of a console BIOS replaced by the core says so, with the import hint; the Kickstart keeps its
    /// 3.0 text.
    #[test]
    fn fallback_notice_console_and_kickstart() {
        use crate::launch_firmware::FirmwareDecision as D;
        let ps = firmware_launch_notice(&D::FallbackFirstTime {
            label: emu_assets::LocalizedText::new(
                "BIOS HLE (intégré au core)",
                "HLE BIOS (built into the core)",
            ),
            wanted: "scph5502.bin".into(),
            others: vec!["scph5501.bin".into()],
        })
        .unwrap();
        let ps = ps.shown(Lang::Fr);
        assert!(ps.starts_with("BIOS absent : le core utilise son remplaçant intégré"));
        assert!(ps.contains("scph5502.bin") && ps.contains("scph5501.bin"));
        assert!(ps.contains("Importer un BIOS"));
        let kick = firmware_launch_notice(&D::FallbackFirstTime {
            label: emu_assets::LocalizedText::same("AROS"),
            wanted: "kick34005.A500".into(),
            others: Vec::new(),
        })
        .unwrap();
        let kick = kick.shown(Lang::Fr);
        assert!(kick.starts_with("kick34005.A500 absent : AROS"));
        assert!(
            pad_mode_row(true).contains("DualShock") && pad_mode_row(false).contains("Numérique")
        );
        assert_eq!(
            memory_card_adopted("swanstation"),
            "Carte mémoire reprise de swanstation"
        );
    }
}

/// « A — Tir »: the name of the button on the pad, then the one the core gave it (control of a custom system).
/// A name equal to the button ([`same_name`]) is not repeated: « A », not « A — A »; a blank one is no name.
pub fn button_with_name(button: &str, core_name: Option<&str>) -> String {
    match core_name.and_then(core_name_text) {
        Some(name) if !same_name(name, button) => format!("{button} — {name}"),
        _ => button.to_owned(),
    }
}

/// A button name from a core as shown: spaces around removed; `None` when nothing is left (no name).
pub(crate) fn core_name_text(name: &str) -> Option<&str> {
    Some(name.trim()).filter(|n| !n.is_empty())
}

/// Two button names read the same: case and surrounding spaces ignored.
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Subtitle above the buttons the core did not name (control screen of a custom system).
pub const KEYS_UNUSED_BY_CORE: Tr = Tr::new("Non utilisés par le core", "Not used by the core");

/// Journal line at the start of a game: how many button names the core announced, and which (`list` is empty
/// when none).
pub fn core_button_names_line(count: usize, list: &str) -> String {
    if count == 0 {
        "button names from the core: none".to_owned()
    } else {
        format!("button names from the core: {count} ({list})")
    }
}

#[cfg(test)]
mod button_name_tests {
    use super::button_with_name;

    #[test]
    fn the_name_of_the_core_follows_the_button_and_its_absence_leaves_it_alone() {
        assert_eq!(button_with_name("A", Some("Tir")), "A — Tir");
        assert_eq!(button_with_name("A", None), "A");
        assert_eq!(button_with_name("A", Some("")), "A");
    }

    #[test]
    fn a_blank_name_is_no_name_and_a_kept_name_loses_its_spaces() {
        assert_eq!(button_with_name("A", Some("   ")), "A");
        assert_eq!(button_with_name("A", Some(" \t ")), "A");
        assert_eq!(button_with_name("L", Some("  Option 1 ")), "L — Option 1");
    }

    #[test]
    fn a_name_equal_to_the_button_is_not_repeated_whatever_the_case_or_the_spaces() {
        assert_eq!(button_with_name("A", Some("A")), "A");
        assert_eq!(button_with_name("A", Some("a")), "A");
        assert_eq!(button_with_name("A", Some("  A  ")), "A");
        assert_eq!(button_with_name("L", Some("Option 1")), "L — Option 1");
    }
}
