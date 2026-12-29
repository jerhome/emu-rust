//! Every user-facing string of the egui layer, in French and in English.

use emu_runtime::{AudioStatus, DiskSlot, JoypadButton};

use crate::game_identity::StateDoubts;
use crate::keyboard::PadStyle;
use crate::ui::CopyKind;
use winit::keyboard::KeyCode;

use crate::hotkeys::HotkeyAction;
use crate::lang::{Lang, Message, Tr, plural, tr};

pub const MENU_TITLE: Tr = Tr::same("Menu");
pub const RESUME: Tr = Tr::new("Reprendre", "Resume");
pub const RESET: Tr = Tr::new("Réinitialiser", "Reset");
pub const SLOT: Tr = Tr::new("Emplacement", "Slot");
pub const SAVE_STATE: Tr = Tr::new("Sauvegarder l'état", "Save state");
pub const LOAD_STATE: Tr = Tr::new("Charger l'état", "Load state");
pub const SLOT_EMPTY: Tr = Tr::new("vide", "empty");
pub const SLOT_UNREADABLE: Tr = Tr::new("illisible", "unreadable");
pub const HELP: Tr = Tr::new("Aide", "Help");
pub const KEYS: Tr = Tr::new("Configuration des touches", "Key bindings");
pub const CORE_OPTIONS: Tr = Tr::new("Options du core", "Core options");
pub const QUIT: Tr = Tr::new("Quitter", "Quit");
pub const BACK_TO_LIBRARY: Tr = Tr::new("Retour à la bibliothèque", "Back to the library");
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
pub const KEYS_CLEARED: Tr = Tr::new("Liaison effacée.", "Key cleared.");
pub const KEYS_CANCELLED: Tr = Tr::new("Réassignation annulée.", "Reassignment canceled.");
pub const KEYS_RESTORED: Tr = Tr::new(
    "Disposition intégrée rétablie.",
    "Built-in layout restored.",
);

/// The keys bound to one button, « — » without any.
pub fn keys_list(l: Lang, keys: &[KeyCode]) -> String {
    if keys.is_empty() {
        return KEYS_UNBOUND.get(l).to_owned();
    }
    keys.iter()
        .map(|k| key_label(l, *k))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Arcade games only: how to pay and start, with the keys of the player.
pub fn arcade_coin(l: Lang, coin: &[KeyCode], start: &[KeyCode]) -> String {
    let (coin, start) = (keys_list(l, coin), keys_list(l, start));
    tr!(
        l,
        "Arcade : Select met une pièce (touche {coin}), Start démarre (touche {start}).",
        "Arcade: Select inserts a coin (key {coin}), Start starts the game (key {start})."
    )
}

pub const OPTIONS_NONE: Tr = Tr::new("Ce core n'a pas d'options.", "This core has no options.");
pub const OPTIONS_MAIN: Tr = Tr::new("Principales", "Main");
pub const OPTIONS_GENERAL: Tr = Tr::new("Général", "General");
pub const OPTIONS_DEFAULTS: Tr = Tr::new(
    "Rétablir les valeurs par défaut",
    "Restore the default values",
);
pub const OPTIONS_HINT: Tr = Tr::new(
    "Gauche / Droite ou Entrée : changer la valeur (appliquée tout de suite).",
    "Left / Right or Enter: change the value (applied right away).",
);

pub const CONFIG_LOCKED: Tr = Tr::new(
    "config.toml est invalide : les changements valent pour cette session mais ne seront pas enregistrés (le fichier \
     n'est pas modifié).",
    "config.toml is invalid: changes apply to this session but will not be saved (the file is left as it is).",
);
pub const UNLOCK: Tr = Tr::new(
    "Remplacer config.toml par les réglages actuels…",
    "Replace config.toml with the current settings…",
);
pub const UNLOCK_CONFIRM: Tr = Tr::new(
    "Le fichier invalide sera écrasé. Confirmer ?",
    "The invalid file will be overwritten. Confirm?",
);
pub const UNLOCK_DONE: Tr = Tr::new(
    "config.toml remplacé par les réglages actuels.",
    "config.toml replaced with the current settings.",
);
pub const YES: Tr = Tr::new("Oui, remplacer", "Yes, replace");
pub const NO: Tr = Tr::new("Non", "No");
pub const CONFIG_SAVED: Tr = Tr::new("Configuration enregistrée.", "Configuration saved.");
pub const PAUSED: Tr = Tr::new("Pause", "Paused");
pub const RESUMED: Tr = Tr::new("Reprise", "Resumed");
pub const FAST_FORWARD_ON: Tr = Tr::new("Avance rapide", "Fast-forward");
pub const RESET_DONE: Tr = Tr::new("Jeu réinitialisé.", "Game reset.");

pub const STATS_TITLE: Tr = Tr::new("Statistiques (F3)", "Statistics (F3)");

pub fn menu_hint(key: KeyCode) -> Message {
    Message::new(|l| tr!(l, "{} : menu", "{}: menu", key_label(l, key)))
}

pub fn port_label(l: Lang, port: usize) -> String {
    tr!(l, "Joueur {}", "Player {}", port + 1)
}

pub fn slot_value(slot: u8) -> String {
    slot.to_string()
}

pub fn slot_saved_at(l: Lang, date: &str) -> String {
    tr!(l, "sauvegardé le {date} (UTC)", "saved on {date} (UTC)")
}

pub fn slot_saved_without_picture(l: Lang, date: &str) -> String {
    tr!(
        l,
        "sauvegardé le {date} (UTC), pas d'image",
        "saved on {date} (UTC), no picture"
    )
}

pub fn state_saved(l: Lang, slot: u8) -> String {
    tr!(l, "État {slot} sauvegardé.", "State {slot} saved.")
}

pub fn state_loaded(l: Lang, slot: u8) -> String {
    tr!(l, "État {slot} chargé.", "State {slot} loaded.")
}

pub fn state_save_failed(slot: u8, e: &dyn std::fmt::Display) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Sauvegarde de l'état {slot} impossible : {e}",
            "Cannot save state {slot}: {e}"
        )
    })
}

pub fn state_load_failed(slot: u8, e: &dyn std::fmt::Display) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Chargement de l'état {slot} impossible : {e}",
            "Cannot load state {slot}: {e}"
        )
    })
}

pub fn slot_selected(slot: u8, info: Option<&str>) -> Message {
    Message::new(|l| {
        let info = info.map_or_else(
            || SLOT_EMPTY.get(l).to_owned(),
            |date| slot_saved_at(l, date),
        );
        format!("{} {slot} ({info})", SLOT.get(l))
    })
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

pub fn stats_audio_status(l: Lang, status: AudioStatus, recoveries: u64) -> String {
    let label = match status {
        AudioStatus::Playing => Tr::new("Lecture", "Playing"),
        AudioStatus::Recovering => Tr::new("Reprise en cours", "Recovering"),
        AudioStatus::Disabled => Tr::new("Désactivé", "Off"),
        _ => Tr::new("Inconnu", "Unknown"),
    };
    tr!(
        l,
        "Sortie audio : {} · reprises : {recoveries}",
        "Audio output: {} · recoveries: {recoveries}",
        label.get(l)
    )
}

pub fn stats_fps(l: Lang, fps: f64) -> String {
    tr!(l, "Images/s : {fps:.1}", "Frames/s: {fps:.1}")
}

pub fn stats_audio(l: Lang, buffered_ms: Option<u128>, target_ms: Option<u128>) -> String {
    match (buffered_ms, target_ms) {
        (Some(b), Some(t)) => tr!(
            l,
            "Audio en file : {b} ms (consigne {t} ms)",
            "Queued audio: {b} ms (target {t} ms)"
        ),
        _ => tr!(l, "Audio : désactivé", "Audio: off"),
    }
}

pub fn stats_xruns(l: Lang, underruns: u64, dropped: u64) -> String {
    tr!(
        l,
        "Xruns : {underruns} · échantillons jetés : {dropped}",
        "Xruns: {underruns} · dropped samples: {dropped}"
    )
}

pub fn stats_frame(l: Lang, frame: u64) -> String {
    tr!(l, "Image n° {frame}", "Frame {frame}")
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
        K::PrintScreen => Tr::new("Impr. écran", "Print Screen"),
        K::ScrollLock => Tr::new("Arrêt défil", "Scroll Lock"),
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
        Self::for_files(dirs, config, &[])
    }

    /// [`Self::of`], plus the folders of files named on the command line (games, core).
    pub(crate) fn for_files(
        dirs: &crate::DataDirs,
        config: &crate::config::Config,
        files: &[&std::path::Path],
    ) -> Self {
        let mut roots = config.library.roots.clone();
        // Outside the data folder with `--system-dir` and `--save-dir`.
        roots.extend([dirs.system.clone(), dirs.saves.clone()]);
        roots.extend(files.iter().filter_map(|f| f.parent()).map(Into::into));
        Self::new(&dirs.root, &roots)
    }

    /// The folders of a launch: its core and its games too.
    pub(crate) fn of_launch(options: &crate::LaunchOptions) -> Self {
        Self::of_game(
            &options.dirs,
            &options.config,
            Some(&options.core),
            &options.content,
        )
    }

    pub(crate) fn of_game(
        dirs: &crate::DataDirs,
        config: &crate::config::Config,
        core: Option<&std::path::Path>,
        content: &crate::GameContent,
    ) -> Self {
        let games = match content {
            crate::GameContent::Files(files) => files.as_slice(),
            _ => &[],
        };
        let files: Vec<_> = games.iter().map(|f| f.as_path()).chain(core).collect();
        Self::for_files(dirs, config, &files)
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

pub const DOS_FIRST_LAUNCH: Tr = Tr::new(
    "Menu DOS : Haut / Bas puis Entrée pour lancer un programme · Droite : le lancer automatiquement la prochaine fois",
    "DOS menu: Up / Down then Enter to launch a program · Right: launch it automatically next time",
);
pub const DOS_CHANGE_PROGRAM: Tr = Tr::new(
    "Changer de programme de démarrage",
    "Change the startup program",
);
pub const DOS_CHANGE_PROGRAM_DONE: Tr = Tr::new(
    "Menu DOS : choisissez le programme (Droite : le lancer automatiquement la prochaine fois)",
    "DOS menu: choose the program (Right: launch it automatically next time)",
);
pub const DOS_RESET: Tr = Tr::new(
    "Réinitialiser les modifications du jeu…",
    "Undo all changes made to the game…",
);
pub const DOS_RESET_TITLE: Tr = Tr::new(
    "Réinitialiser les modifications du jeu",
    "Undo all changes made to the game",
);
pub const DOS_RESET_CONFIRM: Tr = Tr::new(
    "Les sauvegardes de ce jeu, ses réglages (SETUP), le programme de démarrage \
                                     choisi et les correspondances de la manette seront effacés. Vos fichiers \
                                     d'origine ne sont pas touchés. Le jeu redémarre.",
    "The saves of this game, its settings (SETUP), the chosen startup program and the controller mappings will be erased. Your original files are not touched. The game restarts.",
);
pub const DOS_RESET_YES: Tr = Tr::new("Oui, tout réinitialiser", "Yes, undo everything");
pub const DOS_SOUNDFONT_HINT: Tr = Tr::new(
    "Musique MIDI : installez le SoundFont libre GeneralUser GS (32 Mo) depuis l'onglet BIOS de l'écran Cores, \
     ou importez des ROM MT-32, puis redémarrez le jeu.",
    "MIDI music: install the free SoundFont GeneralUser GS (32 MB) from the BIOS tab of the Cores screen, or import \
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

pub const DOS_CONF_REFUSED: Tr = Tr::new(
    "Les fichiers .conf ne se lancent pas : choisissez le dossier ou l'archive du jeu.",
    ".conf files cannot be launched: choose the folder or the archive of the game.",
);

pub fn dos_folder_refused(core: &str) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Le core {core} ne lance pas les dossiers de jeu : choisissez une archive ou une image.",
            "The {core} core does not launch game folders: choose an archive or an image."
        )
    })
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
    match e {
        E::SnapshotTooLarge { limit } => Message::new(|l| {
            tr!(
                l,
                "Dossier de jeu trop gros pour être préparé (limite : {}).",
                "The game folder is too big to be prepared (limit: {}).",
                format_size(l, *limit)
            )
        }),
        E::SnapshotCancelled => {
            Tr::new("Préparation du jeu annulée.", "Game preparation canceled.").into()
        }
        E::UnrepresentableName(p) => Message::new(|l| {
            tr!(
                l,
                "Nom de fichier impossible à préparer : {}",
                "File name that cannot be prepared: {}",
                shown_file_name(p)
            )
        }),
        E::InvalidStart(s) => Message::new(|l| dos_start_invalid(l, s)),
        // Never the raw text of the runtime: it may name a folder.
        other => {
            let why = runtime_reason(other);
            Message::new(|l| {
                tr!(
                    l,
                    "Préparation du jeu impossible : {}",
                    "The game could not be prepared: {}",
                    why.shown(l)
                )
            })
        }
    }
}

// ---- computer systems (ADR 0015) ---------------------------------------------------------------------------

pub const VKBD_CLOSE: Tr = Tr::new("Fermer", "Close");
pub const VKBD_HINT: Tr = Tr::new(
    "Flèches / Tab : choisir · Entrée : taper · Échap : fermer · Ctrl et les autres touches de \
     combinaison restent enfoncées jusqu'à la touche suivante",
    "Arrow keys / Tab: choose · Enter: type · Esc: close · Ctrl and the other modifier keys stay down until the next key",
);
pub const VKBD: Tr = Tr::new("Clavier virtuel", "Virtual keyboard");
pub const DISKS: Tr = Tr::new("Disquettes…", "Disks…");
pub const DISKS_TITLE: Tr = Tr::new("Disquettes", "Floppy disks");
pub const DISKS_NONE: Tr = Tr::new(
    "Aucune disquette dans la liste.",
    "No floppy disk in the list.",
);
pub const DISKS_EMPTY_DRIVE: Tr = Tr::new("Lecteur vide", "Empty drive");
pub const DISKS_CURRENT: Tr = Tr::new("dans le lecteur", "in the drive");
pub const DISKS_OTHER_DRIVE: Tr =
    Tr::new("déjà dans l'autre lecteur", "already in the other drive");
pub const DISKS_EJECT: Tr = Tr::new("Éjecter", "Eject");
pub const DISKS_ADD: Tr = Tr::new(
    "Ajouter une image du même dossier :",
    "Add an image from the same folder:",
);
pub const DISKS_RESET: Tr = Tr::new("Réinitialiser les disquettes…", "Reset disks…");
pub const DISKS_RESET_CONFIRM: Tr = Tr::new(
    "Les copies de travail (avec la progression enregistrée sur les \
                                       disquettes), disquettes ajoutées comprises, ainsi que les disquettes de \
                                       sauvegarde créées par le core, seront effacées et le jeu redémarré depuis \
                                       vos fichiers d'origine, qui ne sont jamais modifiés. Les sauvegardes d'état faites avant \
                                       ne pourront plus être chargées. Confirmer ?",
    "The working copies (with the progress saved on the disks), added disks included, and the save disks created by the core will be erased, and the game will restart from your original files, which are never modified. You will no longer be able to load the states saved before this. Confirm?",
);
pub const DISKS_RESET_YES: Tr = Tr::new("Oui, réinitialiser", "Yes, reset");
const COMPUTER_COPY_LOST: Tr = Tr::new(
    "Ce que le jeu y a écrit sera perdu, y compris sur les disquettes ajoutées. Votre fichier d'origine n'est pas \
     touché. Les états sauvegardés faits avec cette copie ne se chargeront plus. Les autres sauvegardes du jeu sont \
     gardées.",
    "What the game wrote there will be lost, on the added disks too. Your original file is not touched. The states \
     saved with this copy will no longer load. The other saves of the game are kept.",
);
const CARTRIDGE_COPY_LOST: Tr = Tr::new(
    "Ce que le jeu y a écrit sera perdu. Votre fichier d'origine n'est pas touché. Les autres sauvegardes du jeu sont \
     gardées. Les états sauvegardés quand cette machine était un ordinateur, s'il y en a, ne se chargeront plus.",
    "What the game wrote there will be lost. Your original file is not touched. The other saves of the game are kept. \
     States saved while this machine was a computer, if any, will no longer load.",
);
const FROM_ORIGINAL: Tr = Tr::new(
    "Repartir du fichier d'origine…",
    "Start over from the original file…",
);
const FROM_ORIGINAL_YES: Tr = Tr::new("Oui, repartir de l'original", "Yes, start over");

/// Entry of the menu that throws the kept copy away (design v8.6 section 5.5).
pub(crate) fn reset_entry(kind: CopyKind) -> Tr {
    match kind {
        CopyKind::Official | CopyKind::Computer => DISKS_RESET,
        CopyKind::Cartridge => FROM_ORIGINAL,
    }
}

/// What is asked before the copy is thrown away, also when it is deleted from the library.
pub(crate) fn reset_confirm(kind: CopyKind) -> Tr {
    match kind {
        CopyKind::Official => DISKS_RESET_CONFIRM,
        CopyKind::Computer => COMPUTER_COPY_LOST,
        CopyKind::Cartridge => CARTRIDGE_COPY_LOST,
    }
}

pub(crate) fn reset_yes(kind: CopyKind) -> Tr {
    match kind {
        CopyKind::Official | CopyKind::Computer => DISKS_RESET_YES,
        CopyKind::Cartridge => FROM_ORIGINAL_YES,
    }
}

/// Said with the question that deletes these copies, whose original is not known. Never empty.
pub(crate) fn last_copies_lost(l: Lang, names: &[String]) -> String {
    let quoted: Vec<String> = names
        .iter()
        .map(|n| {
            let n = sanitize_core_text(n);
            tr!(l, "« {n} »", "“{n}”")
        })
        .collect();
    match quoted.as_slice() {
        [others @ .., last] if !others.is_empty() => {
            let others = others.join(", ");
            tr!(
                l,
                "{others} et {last} seront effacées aussi. Leurs fichiers d'origine ne sont pas connus : ces copies \
                 sont peut-être les seules.",
                "{others} and {last} will be erased too. Their original files are not known: these copies may be the \
                 only ones."
            )
        }
        one => {
            let name = one.concat();
            tr!(
                l,
                "{name} sera effacée aussi. Son fichier d'origine n'est pas connu : cette copie est peut-être la \
                 seule.",
                "{name} will be erased too. Its original file is not known: this copy may be the only one."
            )
        }
    }
}

pub const GAME_RESTARTS: Tr = Tr::new("Le jeu redémarre.", "The game restarts.");
pub const ORIGINAL_MISSING: Tr = Tr::new(
    "L'original est introuvable ou ne peut pas être vérifié : cette copie est peut-être la dernière.",
    "The original cannot be found or checked: this copy may be the last one.",
);
pub const DISKS_HINT: Tr = Tr::new(
    "Entrée sur une disquette : l'insérer. Raccourci : touche hôte + D (suivante).",
    "Enter on a disk: insert it. Shortcut: host key + D (next one).",
);
pub const DISKS_UNAVAILABLE: Tr = Tr::new(
    "Ce core ne permet pas de changer de disquette.",
    "This core cannot change disks.",
);
pub const COMPUTER: Tr = Tr::new("Clavier et souris…", "Keyboard and mouse…");
pub const COMPUTER_TITLE: Tr = Tr::new("Clavier et souris", "Keyboard and mouse");
pub const KEYBOARD_MODE: Tr = Tr::new("Mode du clavier (ce jeu)", "Keyboard mode (this game)");
pub const MODE_KEYBOARD: Tr = Tr::new(
    "Clavier (toutes les touches vers la machine)",
    "Keyboard (every key goes to the machine)",
);
pub const MODE_JOYSTICK: Tr = Tr::new(
    "Joystick (ZQSD / flèches, J, K)",
    "Joystick (WASD / arrow keys, J, K)",
);
pub const AUTO_CAPTURE: Tr = Tr::new(
    "Capturer la souris au clic (ce jeu)",
    "Capture the mouse on click (this game)",
);
pub const ON: Tr = Tr::new("oui", "yes");
pub const OFF: Tr = Tr::new("non", "no");
pub const SENSITIVITY: Tr = Tr::new(
    "Sensibilité de la souris (tous les jeux)",
    "Mouse sensitivity (all games)",
);
pub const OPTIONS_SCOPE: Tr = Tr::new("Portée des changements", "Changes apply to");
pub const SCOPE_GAME: Tr = Tr::new("ce jeu", "this game");
pub const SCOPE_ALL: Tr = Tr::new("tous les jeux", "all games");
pub const OPTION_GAME_MARK: Tr = Tr::new("(ce jeu)", "(this game)");
pub const RESTART_GAME: Tr = Tr::new(
    "Redémarrer le jeu (options « Requires restarting »)",
    "Restart the game (\"Requires restarting\" options)",
);
pub const MODE_SWITCHED_KEYBOARD: Tr = Tr::new(
    "Mode clavier : toutes les touches vont à la machine.",
    "Keyboard mode: every key goes to the machine.",
);
pub const MODE_SWITCHED_JOYSTICK: Tr = Tr::new(
    "Mode joystick : ZQSD / flèches et J, K pilotent le joystick.",
    "Joystick mode: WASD / arrow keys and J, K control the joystick.",
);
pub const MOUSE_RELEASED: Tr = Tr::new("Souris libérée.", "Mouse released.");

// ---- 8-bit computers (CPC, C64; design v5.0 §2.3-§2.5, §4) -------------------------------------------------------

pub const TAPE: Tr = Tr::new("Cassette :", "Tape:");
pub const TAPE_PLAY: Tr = Tr::new("Lecture", "Play");
pub const TAPE_STOP: Tr = Tr::new("Arrêt", "Stop");
pub const TAPE_REWIND: Tr = Tr::new("Rembobiner", "Rewind");
pub const TAPE_PLAYING: Tr = Tr::new("Cassette : lecture", "Tape: playing");
pub const TAPE_STOPPED: Tr = Tr::new("Cassette : arrêt", "Tape: stopped");
pub const TAPE_REWOUND: Tr = Tr::new("Cassette : rembobinage", "Tape: rewinding");
pub const FAST_LOAD_ON: Tr = Tr::new("Chargement accéléré", "Fast loading");
pub const FAST_LOAD_OFF: Tr = Tr::new(
    "Chargement terminé : vitesse normale",
    "Loading finished: normal speed",
);
pub const FAST_FORWARD_INHIBITED: Tr = Tr::new(
    "Avance rapide indisponible pendant le chargement accéléré.",
    "Fast-forward is not available during fast loading.",
);

pub fn joyport_row(l: Lang, port: u8, forced: bool) -> String {
    if forced {
        tr!(
            l,
            "Port joystick : {port} (fixé par le nom du fichier)",
            "Joystick port: {port} (set by the file name)"
        )
    } else {
        tr!(l, "Port joystick : {port}", "Joystick port: {port}")
    }
}

pub fn joyport_switched(port: &str) -> Message {
    Message::new(|l| tr!(l, "Joystick sur le port {port}", "Joystick on port {port}"))
}

/// Menu row of the pad mode (design v7.0 §2.4).
pub fn pad_mode_row(l: Lang, dualshock: bool) -> String {
    let mode = if dualshock {
        Tr::new("DualShock (analogique)", "DualShock (analog)")
    } else {
        Tr::new("Numérique", "Digital")
    };
    tr!(l, "Manette : {}", "Controller: {}", mode.get(l))
}

pub fn pad_mode_switched(dualshock: bool) -> Tr {
    if dualshock {
        Tr::new(
            "Manette DualShock : sticks analogiques (retenu pour ce jeu)",
            "DualShock controller: analog sticks (remembered for this game)",
        )
    } else {
        Tr::new(
            "Manette numérique : le stick gauche fait la croix (retenu pour ce jeu)",
            "Digital controller: the left stick acts as the D-pad (remembered for this game)",
        )
    }
}

pub const PAD_MODE_REFUSED: Tr = Tr::new(
    "Le core refuse la manette DualShock : manette numérique conservée.",
    "The core refuses the DualShock controller: digital controller kept.",
);

/// The memory card of this game was copied from another core of the same family (design v7.0 §2.3).
pub fn memory_card_adopted(source: &str) -> Message {
    let source = sanitize_core_text(source);
    Message::new(|l| {
        tr!(
            l,
            "Carte mémoire reprise de {source}",
            "Memory card taken from {source}"
        )
    })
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

pub fn launch_ignored(error: &Message) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Commande de démarrage de ce jeu ignorée : {}",
            "Startup command of this game ignored: {}",
            error.shown(l)
        )
    })
}

/// OSD of a launch in joystick mode (design v5.0 §4): how to type on the machine's keyboard.
pub fn joystick_launch_hint(host: KeyCode) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Joystick : ZQSD + J / K · {} + J : clavier",
            "Joystick: WASD + J / K · {} + J: keyboard",
            key_label(l, host)
        )
    })
}
pub const MOUSE_FALLBACK: Tr = Tr::new(
    "Souris sans capture (mode de repli) : gardez le pointeur sur l'image.",
    "Mouse not captured (fallback mode): keep the pointer over the picture.",
);
pub const STATES_DISKS_WARNING: Tr = Tr::new(
    "Attention : l'état sauvegardé ne contient pas les disquettes ; \
                                        recharger un état après des écritures disque peut être incohérent.",
    "Warning: a saved state does not contain the disks; loading a state after the game wrote to a disk may leave them inconsistent.",
);
pub const NO_DISK_CONTROL: Tr = Tr::new(
    "Ce core ne permet pas de changer de disquette.",
    "This core cannot change disks.",
);
pub const GAME_OPTIONS_LOCKED: Tr = Tr::new(
    "Options du jeu invalides : fichier conservé, changements non enregistrés.",
    "Invalid game options: the file is kept, changes are not saved.",
);

pub const GAMEPAD_UNAVAILABLE: Tr = Tr::new(
    "Manettes indisponibles sur ce système : clavier seul.",
    "Controllers are not available on this system: keyboard only.",
);
pub const GAMEPAD_PAUSED: Tr = Tr::new(
    "Manette déconnectée : jeu en pause.",
    "Controller disconnected: game paused.",
);

pub fn gamepad_unrecognized(name: &str) -> Message {
    let name = sanitize_core_text(name);
    Message::new(|l| {
        let tab = crate::library::text::TAB_PADS.get(l);
        tr!(
            l,
            "Manette non reconnue : {name}. À configurer après la partie : Réglages > {tab} > Configurer.",
            "Controller not recognized: {name}. Set it up after the game: Settings > {tab} > Set up."
        )
    })
}

/// `port` is 0-based.
pub fn gamepad_connected(name: &str, port: usize) -> Message {
    let (name, player) = (sanitize_core_text(name), port + 1);
    Message::new(|l| {
        tr!(
            l,
            "Manette connectée : {name} (joueur {player})",
            "Controller connected: {name} (player {player})"
        )
    })
}

pub fn gamepad_disconnected(port: usize) -> Message {
    let player = port + 1;
    Message::new(|l| {
        tr!(
            l,
            "Manette déconnectée (joueur {player})",
            "Controller disconnected (player {player})"
        )
    })
}

pub fn vkbd_title(l: Lang, machine: &str) -> String {
    tr!(l, "Clavier {machine}", "{machine} keyboard")
}

pub fn host_hint(l: Lang, host: KeyCode) -> String {
    let h = key_label(l, host);
    tr!(
        l,
        "{h} : menu · {h} + J : clavier / joystick · {h} + K : clavier virtuel · {h} + M : souris",
        "{h}: menu · {h} + J: keyboard / joystick · {h} + K: virtual keyboard · {h} + M: mouse"
    )
}

pub fn mouse_captured(host: KeyCode) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Souris capturée — {} pour libérer",
            "Mouse captured — {} to release it",
            key_label(l, host)
        )
    })
}

/// Disk menu entry: « CD… » for a system of CDs (design v6.0 §3.5).
pub fn disks_menu(disc: bool) -> Tr {
    if disc { CDS } else { DISKS }
}

pub fn disks_title(disc: bool) -> Tr {
    if disc { CDS_TITLE } else { DISKS_TITLE }
}

pub fn disks_none(disc: bool) -> Tr {
    if disc { CDS_NONE } else { DISKS_NONE }
}

pub fn disks_hint(disc: bool) -> Tr {
    if disc { CDS_HINT } else { DISKS_HINT }
}

pub const CDS: Tr = Tr::new("CD…", "CDs…");
pub const CDS_TITLE: Tr = Tr::new("CD", "CDs");
pub const CDS_NONE: Tr = Tr::new("Aucun CD dans la liste.", "No CD in the list.");
pub const CDS_HINT: Tr = Tr::new(
    "Entrée sur un CD : l'insérer (« Éjecter » d'abord si le jeu demande d'ouvrir le \
                            lecteur).",
    "Enter on a CD: insert it (\"Eject\" first if the game asks to open the drive).",
);

/// « Disquette 2/3 : … », « CD 2/3 : … » for a system of CDs.
pub fn media_inserted(l: Lang, disc: bool, slot: &DiskSlot, total: usize) -> String {
    let (n, label) = (slot.index + 1, slot_label(l, slot));
    if disc {
        tr!(l, "CD {n}/{total} : {label}", "CD {n}/{total}: {label}")
    } else {
        tr!(
            l,
            "Disquette {n}/{total} : {label}",
            "Disk {n}/{total}: {label}"
        )
    }
}

/// Name of a disk of the list. One without a file nor a name of its own is only a number, `Disk 2` for the runtime.
pub fn slot_label(l: Lang, slot: &DiskSlot) -> String {
    let n = slot.index + 1;
    if slot.path.is_none() && slot.label == format!("Disk {n}") {
        return tr!(l, "Disque {n}", "Disk {n}");
    }
    sanitize_core_text(&slot.label)
}

/// `computer`: an official one. For the others, the game may be the same and only the machine or the core have changed,
/// and it may have no disk.
pub fn work_dir_notice(n: &emu_runtime::WorkDirNotice, computer: bool) -> Message {
    match n {
        emu_runtime::WorkDirNotice::SourceChanged { previous } if !computer => Message::new(|l| {
            tr!(
                l,
                "Nouvelle copie de travail pour ce jeu ; l'ancienne est gardée dans {}",
                "New working copy for this game; the old one is kept in {}",
                shown_file_name(previous)
            )
        }),
        emu_runtime::WorkDirNotice::SourceChanged { previous } => Message::new(|l| {
            tr!(
                l,
                "Image source modifiée : nouvelles copies de travail ; l'ancienne progression reste dans {}",
                "The source image changed: new working copies; the earlier progress stays in {}",
                shown_file_name(previous)
            )
        }),
        emu_runtime::WorkDirNotice::SameName => Tr::new(
            "Autre jeu du même nom : copies de travail séparées",
            "Another game has the same name: separate working copies",
        )
        .into(),
    }
}

// ---- computers and cartridges of the machines added by the user (design v8.6) -----------------------------------

pub const ENGINE_IN_PLACE: Tr = Tr::new(
    "Ce moteur de jeu lit vos fichiers directement et pourrait les modifier.",
    "This game engine reads your files directly and could change them.",
);
pub const SEVERAL_MACHINES: Tr = Tr::new(
    "Plusieurs de vos machines utilisent ce core : leurs réglages ne sont pas appliqués. Lancez le jeu depuis la \
     bibliothèque.",
    "Several of your machines use this core: their settings are not applied. Start the game from the library.",
);
pub const FIRST_DISK_STARTED: Tr = Tr::new(
    "Ce core ne sait pas changer de disquette : la première est lancée.",
    "This core cannot change disks: the first one is started.",
);
pub const WHICH_DISK: Tr = Tr::new("Quel disque lancer ?", "Which disk to start?");
pub const NO_DISK_CHANGE: Tr = Tr::new(
    "Ce core ne sait pas changer de disquette pendant la partie.",
    "This core cannot change disks during the game.",
);
pub const UNPROTECTED_COPY_KEPT: Tr = Tr::new(
    "La copie déjà enregistrée est gardée, mais cette partie ne l'utilisera pas.",
    "The copy already saved is kept, but this session will not use it.",
);

/// `cause`: one line, in English.
pub fn disks_refused(l: Lang, cause: &str) -> String {
    tr!(
        l,
        "Le core n'a pas accepté toutes les disquettes du jeu. Cause : {cause}",
        "The core did not accept all the disks of the game. Cause: {cause}"
    )
}

/// `n` starts at 1. The name is that of a file of the user.
pub fn disk_choice(l: Lang, n: usize, file: &str) -> String {
    let file = sanitize_core_text(file);
    tr!(l, "Disquette {n} : {file}", "Disk {n}: {file}")
}

pub fn too_many_disks(n: usize) -> Message {
    let max = emu_runtime::MAX_MEDIA_IMAGES;
    Message::new(|l| {
        tr!(
            l,
            "Ce jeu a {n} disquettes : emu-rust en accepte {max} au plus.",
            "This game has {n} disks: emu-rust accepts {max} at most."
        )
    })
}

/// The question of a game that is not on disks.
pub fn unprotected_game(l: Lang, game: &str) -> String {
    let game = sanitize_core_line(game);
    tr!(
        l,
        "emu-rust ne peut pas protéger la copie de travail de « {game} ». Vous pouvez jouer quand même, mais ce que le \
         jeu écrira dans son fichier sera perdu en quittant.",
        "emu-rust cannot protect the working copy of \"{game}\". You can play anyway, but what the game writes to its \
         file will be lost when you quit."
    )
}

fn not_enough_space(needed: u64, free: u64) -> Message {
    Message::new(|l| {
        let (needed, free) = (format_size(l, needed), format_size(l, free));
        tr!(
            l,
            "Pas assez de place pour la copie de travail du jeu : il faut {needed}, il reste {free}. Rien n'a été écrit. \
             Libérez de la place puis relancez.",
            "Not enough space for the working copy of the game: {needed} needed, {free} free. Nothing was written. Free \
             some space and try again."
        )
    })
}

// ---- built-in file browser (file_picker.rs) ----------------------------------------------------------------

pub const BROWSER_UP: Tr = Tr::new("Dossier parent", "Parent folder");
pub const BROWSER_GO: Tr = Tr::new("Aller", "Go");
pub const BROWSER_CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const BROWSER_EMPTY: Tr = Tr::new("Dossier vide.", "Empty folder.");
pub const BROWSER_LOADING: Tr = Tr::new("Chargement…", "Loading…");
pub const BROWSER_ONLY_HIDDEN: Tr = Tr::new(
    "Aucun fichier visible (fichiers cachés masqués).",
    "No visible file (hidden files are not shown).",
);
pub const BROWSER_LIST_FAILED: Tr = Tr::new(
    "Lecture du dossier interrompue.",
    "Reading the folder was interrupted.",
);

pub fn browser_truncated(l: Lang, max: usize) -> String {
    tr!(
        l,
        "{max} premiers éléments affichés",
        "Only the first {max} items are shown"
    )
}
pub const BROWSER_PATH_HINT: Tr = Tr::new(
    "chemin d'un dossier ou d'un fichier",
    "path of a folder or a file",
);

/// The path is the one the player typed.
pub fn browser_not_found(typed: &str) -> Message {
    Message::new(|l| tr!(l, "introuvable : {typed}", "not found: {typed}"))
}

pub fn browser_filter(l: Lang, extensions: &[String]) -> String {
    tr!(
        l,
        "Fichiers affichés : .{}",
        "Files shown: .{}",
        extensions.join(", .")
    )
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
        shown_file_name(path)
    )
}

/// « Réinitialiser les disquettes » refused or failed; said by the library, where the game is not started again.
pub fn reset_failed(title: &str, why: &Message) -> Message {
    let title = sanitize_core_line(title);
    Message::new(|l| {
        tr!(
            l,
            "La réinitialisation de « {title} » a échoué : {}",
            "The reset of \"{title}\" failed: {}",
            why.shown(l)
        )
    })
}

/// A working copy that cannot be locked, on the command line: the confirmation only exists in the library.
pub const LAUNCH_UNPROTECTED: Tr = Tr::new(
    "la copie de travail du jeu ne peut pas être protégée : ce que le jeu écrit serait \
     perdu en quittant. Lancez ce jeu depuis la bibliothèque, qui propose de jouer \
     quand même.",
    "the working copy of the game cannot be protected: what the game writes would be lost when you quit. Launch this game from the library, which offers to play anyway.",
);

/// The reset stopped after the floppies.
pub fn reset_partly_failed(title: &str, why: &Message) -> Message {
    let title = sanitize_core_line(title);
    Message::new(|l| {
        tr!(
            l,
            "Les disquettes de « {title} » ont bien été réinitialisées, mais pas la sauvegarde du core : {}",
            "The disks of \"{title}\" were reset, but not the save made by the core: {}",
            why.shown(l)
        )
    })
}

/// The command line extracts a CD without asking (design v8.1 §9.3.7).
pub fn disc_extracting(bytes: u64) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Extraction du CD dans le cache ({}). La première fois peut être longue.",
            "Extracting the CD to the cache ({}). The first time may take a while.",
            in_mb(l, bytes)
        )
    })
}

pub fn disc_over_limit(bytes: u64) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Le cache dépassera sa limite : il occupera {}, les autres copies sont à garder.",
            "The cache will exceed its limit: it will take {}, the other copies have to be kept.",
            in_mb(l, bytes)
        )
    })
}

/// The copies to keep take more than `[library] archive_cache_mb`: `total` and `limit` in bytes.
pub fn copies_over_limit(total: u64, limit: u64) -> Message {
    Message::new(|l| {
        let tab = crate::library::text::TAB_STORAGE.get(l);
        tr!(
            l,
            "Les copies à garder dépassent la place prévue ({} sur {}) : augmentez le cache dans les Réglages › {tab}.",
            "The copies to keep take up more than the space allowed ({} of {}): increase the cache in Settings › {tab}.",
            in_mb(l, total),
            in_mb(l, limit)
        )
    })
}

pub const DISC_32X_OTHER_CORE: Tr = Tr::new(
    "Ce CD demande la 32X, que seul le core picodrive gère : il est lancé avec le \
                                       core demandé.",
    "This CD needs the 32X, which only the picodrive core handles: it is launched with the core you asked for.",
);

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
    "this DOS game lists a .7z archive among its disks, which its core cannot read: launch the archive on its own, or extract it.",
);
pub const DOS_7Z_ADDED: Tr = Tr::new(
    "Ce core DOS ne lit pas les .7z : décompressez l'archive avant de l'ajouter.",
    "This DOS core cannot read .7z files: extract the archive before adding it.",
);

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
    use emu_runtime::RuntimeError as E;
    Some(match e {
        // A read or a write that failed for now; the runtime's own messages of this kind say enough.
        E::Extraction {
            archive,
            source: emu_runtime::ArchiveError::Io(io),
        } if io.get_ref().is_none() => Message::new(|l| {
            tr!(
                l,
                "{} : lecture ou écriture impossible pour le moment ({io}) : réessayez.",
                "{}: cannot be read or written for now ({io}): try again.",
                sanitize_core_line(archive)
            )
        }),
        E::Extraction { archive, source } => {
            Message::new(|l| about_file(l, &sanitize_core_line(archive), &source.to_string()))
        }
        E::CacheTooSmall {
            archive,
            needed,
            limit,
        } => Message::new(|l| {
            let tab = crate::library::text::TAB_STORAGE.get(l);
            tr!(
                l,
                "{} : une fois décompressé, ce jeu occupe {}, plus que le cache ({}) : augmentez le cache dans les \
                 Réglages › {tab}.",
                "{}: once extracted, this game takes {}, more than the cache ({}): increase the cache in Settings › {tab}.",
                sanitize_core_line(archive),
                in_mb(l, *needed),
                in_mb(l, *limit)
            )
        }),
        E::DiscSheet { archive, reason } => {
            let reason = format!("{}.", sanitize_core_line(reason));
            Message::new(|l| about_file(l, &sanitize_core_line(archive), &reason))
        }
        E::PreparedFileRefused { name } => Message::new(|l| {
            tr!(
                l,
                "le core n'accepte pas le fichier sorti de l'archive ({}). Mettez le core à jour ou choisissez-en un autre \
                 (écran Cores).",
                "the core does not accept the file taken out of the archive ({}). Update the core or choose another one \
                 (Cores screen).",
                sanitize_core_line(name)
            )
        }),
        E::WorkingCopiesInUse { game } => Message::new(|l| {
            tr!(
                l,
                "copies de travail de « {} » utilisées par une autre fenêtre : réessayez.",
                "another window is using the working copies of \"{}\": try again.",
                sanitize_core_line(game)
            )
        }),
        E::LastCopy => ORIGINAL_MISSING.into(),
        E::GameMayBeOpen => Message::new(|l| {
            tr!(
                l,
                "impossible de vérifier que le jeu est fermé, à cause de l'emplacement du dossier des sauvegardes.",
                "cannot check that the game is closed, because of where the saves folder is."
            )
        }),
        E::UnprotectedCopy | E::UnprotectedSavedCopy => Message::new(|l| {
            tr!(
                l,
                "la copie de travail du jeu ne peut pas être protégée : ce que le jeu écrit pourrait être perdu.",
                "the working copy of the game cannot be protected: what the game writes could be lost."
            )
        }),
        _ => return None,
    })
}

/// Why the CD of an archive cannot be used, and what to do about it.
pub(crate) fn disc_refusal(refusal: emu_library::ArchivedDiscRefusal) -> Message {
    use emu_library::ArchivedDiscRefusal as R;
    match refusal {
        R::SeveralDiscs => Tr::new(
            "Plusieurs CD dans l'archive : décompressez-la, ou convertissez chaque CD en CHD.",
            "Several CDs in the archive: extract it, or convert each CD to CHD.",
        ),
        R::TrackWithoutCue => Tr::new(
            "Piste de CD sans fichier .cue dans l'archive : ajoutez le .cue, ou décompressez-la.",
            "CD track without a .cue file in the archive: add the .cue, or extract the archive.",
        ),
        R::NoTrack => Tr::new(
            "Fichier .cue sans piste lisible dans l'archive (pistes .ecm, par exemple) : remettez les pistes en \
             .bin, ou convertissez le CD en CHD.",
            ".cue file without a readable track in the archive (.ecm tracks, for instance): convert the tracks back \
             to .bin, or convert the CD to CHD.",
        ),
        R::SameName => Tr::new(
            "Deux fichiers du CD auraient le même nom une fois extraits : décompressez l'archive et renommez-les.",
            "Two files of the CD would have the same name once extracted: extract the archive and rename them.",
        ),
        R::TooLarge => Tr::new(
            "CD trop gros : 2 Gio au plus une fois extrait.",
            "CD too large: 2 GiB at most once extracted.",
        ),
        other => return Message::same(other.message()),
    }
    .into()
}

/// Why a game could not be extracted, without the folder of the file.
pub(crate) fn preparation_error(e: &emu_runtime::RuntimeError) -> Message {
    runtime_reason(e)
}

/// An error of the runtime for the Journal: one line, in English, where files are named without their folder.
pub(crate) fn runtime_detail(e: &emu_runtime::RuntimeError) -> String {
    use emu_runtime::{LibretroError as L, RuntimeError as E};
    let mut text = e.to_string();
    if let E::Io { path, .. }
    | E::Archive { path, .. }
    | E::NoContentInArchive(path)
    | E::ContentTooLarge { path, .. }
    | E::DiskFull { path }
    | E::NotEnoughSpace { path, .. }
    | E::RemovalRefused { path, .. }
    | E::UnrepresentableName(path)
    | E::Libretro(
        L::Load { path, .. }
        | L::Io { path, .. }
        | L::LoadGameFailed { path, .. }
        | L::CoreCopy { path, .. },
    ) = e
        && let Some(name) = path.file_name()
    {
        // The cause may say the path again (loader of the system).
        text = text.replace(&path.display().to_string(), &name.to_string_lossy());
    }
    sanitize_core_line(&text)
}

/// A runtime error, without any folder. The detail of the runtime, in English, goes to the Journal.
pub(crate) fn runtime_reason(e: &emu_runtime::RuntimeError) -> Message {
    known_reason(e).unwrap_or_else(|vague| {
        tracing::warn!("detail: {}", runtime_detail(e));
        vague
    })
}

/// A sentence that does not say why, then the cause of the runtime.
fn with_cause(text: &Message, cause: &str) -> Message {
    Message::new(|l| tr!(l, "{} Cause : {cause}", "{} Cause: {cause}", text.shown(l)))
}

/// `Err`: the text does not say everything, the detail also goes to the Journal.
fn known_reason(e: &emu_runtime::RuntimeError) -> Result<Message, Message> {
    use emu_runtime::{LibretroError as L, RuntimeError as E};
    if let Some(shown) = extraction_error(e) {
        return Ok(shown);
    }
    Ok(match e {
        E::Io { path, source } | E::Libretro(L::Io { path, source }) => {
            Message::new(|l| about_file(l, &shown_file_name(path), &source.to_string()))
        }
        E::DiskFull { path } => Message::new(|l| {
            tr!(
                l,
                "disque plein pendant l'écriture de {} : libérez de la place puis relancez.",
                "the disk is full, {} could not be written: free some space and try again.",
                shown_file_name(path)
            )
        }),
        E::NotEnoughSpace { needed, free, .. } => not_enough_space(*needed, *free),
        E::DiskInserted => DISKS_INSERTED_REFUSED.into(),
        E::DiskListFull { .. } => DISKS_LIST_FULL.into(),
        E::NoDiskControl => NO_DISK_CONTROL.into(),
        E::UnprotectedSession => RESET_UNPROTECTED.into(),
        E::InvalidStart(start) => Message::new(|l| dos_start_invalid(l, start)),
        E::SnapshotCancelled => {
            Message::new(|l| tr!(l, "préparation annulée.", "preparation canceled."))
        }
        E::SnapshotTooLarge { .. } => Message::new(|l| {
            tr!(
                l,
                "jeu trop gros pour être préparé.",
                "the game is too big to be prepared."
            )
        }),
        E::UnrepresentableName(path) => Message::new(|l| {
            tr!(
                l,
                "nom de fichier impossible à préparer : {}",
                "file name that cannot be prepared: {}",
                shown_file_name(path)
            )
        }),
        E::NoContentInArchive(path) => Message::new(|l| {
            tr!(
                l,
                "{} : aucun fichier de l'archive n'est accepté par le core.",
                "{}: the core accepts no file of the archive.",
                shown_file_name(path)
            )
        }),
        E::ContentTooLarge { path, size } => {
            // A bare file and an entry of an archive have their own limits: the one that was passed.
            let limits = [emu_runtime::MAX_CONTENT_SIZE, emu_runtime::MAX_COPY_BYTES];
            let limit = limits.into_iter().rev().find(|max| size > max);
            Message::new(|l| {
                let (name, size) = (shown_file_name(path), format_size(l, *size));
                match limit.map(|max| format_size(l, max)) {
                    Some(max) => tr!(
                        l,
                        "{name} : trop gros ({size}, {max} au plus).",
                        "{name}: too big ({size}, {max} at most)."
                    ),
                    None => tr!(
                        l,
                        "{name} : trop gros ({size}).",
                        "{name}: too big ({size})."
                    ),
                }
            })
        }
        E::Archive { path, message } => {
            let text = Message::new(|l| {
                tr!(
                    l,
                    "{} : archive illisible.",
                    "{}: unreadable archive.",
                    shown_file_name(path)
                )
            });
            return Err(with_cause(&text, &sanitize_core_line(message)));
        }
        E::RemovalRefused { path, reason } => {
            let text = Message::new(|l| {
                tr!(
                    l,
                    "suppression de {} refusée : rien n'a été supprimé.",
                    "deletion of {} refused: nothing was deleted.",
                    shown_file_name(path)
                )
            });
            // The rest of the detail says the refusal again.
            return Err(with_cause(&text, &sanitize_core_line(reason)));
        }
        E::InvalidMediaSet(why) => {
            let text = Tr::new(
                "cette liste de disquettes n'est pas utilisable.",
                "this list of disks cannot be used.",
            );
            return Err(with_cause(&text.into(), &sanitize_core_line(why)));
        }
        E::InvalidLaunch(why) => {
            let text = Tr::new(
                "commande de lancement non valide.",
                "invalid startup command.",
            );
            return Err(with_cause(&text.into(), &sanitize_core_line(why)));
        }
        E::Libretro(_) => {
            let text = Tr::new(
                "le core a refusé l'opération.",
                "the core refused the operation.",
            );
            return Err(with_cause(&text.into(), &runtime_detail(e)));
        }
        _ => {
            let text = Tr::new(
                "erreur inattendue (détail dans le Journal).",
                "unexpected error (details in the Log).",
            );
            return Err(with_cause(&text.into(), &runtime_detail(e)));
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
                        "the file \"{entry}\" has a name that cannot be used (a character such as \":\")."
                    )
                } else {
                    tr!(
                        l,
                        "le fichier « {entry} » a le même nom qu'un autre, aux majuscules près.",
                        "the file \"{entry}\" has the same name as another one, except for uppercase and lowercase."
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
    if let U::Runtime(e) = e
        && let Some(message) = extraction_error(e)
    {
        return message;
    }
    match e {
        U::Content(message) => message.clone(),
        U::Runtime(E::DiskFull { path }) => Message::new(|l| {
            tr!(
                l,
                "Disque plein : la copie de travail ({}) n'a pas pu être écrite. Libérez de la place puis relancez.",
                "The disk is full: the working copy ({}) could not be written. Free some space and try again.",
                shown_file_name(path)
            )
        }),
        U::Runtime(
            e @ (E::NotEnoughSpace { .. }
            | E::ContentTooLarge { .. }
            | E::InvalidMediaSet(_)
            | E::NoContentInArchive(_)
            | E::NoDiskControl),
        ) => runtime_reason(e),
        U::Runtime(E::DiskListFull { .. }) => DISKS_LIST_FULL.into(),
        U::Runtime(E::Libretro(L::CoreCopy { path, source })) => {
            Message::new(|l| core_copy_failed(l, path, source))
        }
        other => Message::same(other.to_string()),
    }
}

/// The files, below the system folder, without which the core crashes: the game is not started.
pub fn required_files_missing(core: &str, files: &[String]) -> Message {
    let files = files.join(", ");
    Message::new(|l| {
        tr!(
            l,
            "Il manque des fichiers système que vous devez fournir : {files}. Sans eux, le core {core} planterait : \
             le jeu n'est pas lancé. Copiez-les dans le dossier « system », puis relancez.",
            "System files that you have to provide are missing: {files}. Without them, the core {core} would crash: \
             the game was not started. Copy them into the \"system\" folder, then try again."
        )
    })
}

pub fn disk_failed(e: &Message) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Changement de disquette impossible : {}",
            "Cannot change the disk: {}",
            e.shown(l)
        )
    })
}

pub fn disk_added(label: &str) -> Message {
    let label = sanitize_core_text(label);
    Message::new(|l| tr!(l, "Disquette ajoutée : {label}", "Disk added: {label}"))
}

pub fn game_options_failed(e: &dyn std::fmt::Display) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Options du jeu non enregistrées : {e}",
            "Game options not saved: {e}"
        )
    })
}

pub fn sensitivity_value(v: f32) -> String {
    format!("{v:.1}")
}

pub fn host_key_line(l: Lang, host: KeyCode) -> String {
    tr!(
        l,
        "Touche hôte : {} ([hotkeys] host_key dans config.toml ; Cmd droit = SuperRight)",
        "Host key: {} ([hotkeys] host_key in config.toml; right Cmd = SuperRight)",
        key_label(l, host)
    )
}

// ---- game identity, added disks (2.1, design v2.1-identite-disques) ---------------------------------------------

pub const IDENTITY_FALLBACK: Tr = Tr::new(
    "Registre des jeux inutilisable : sauvegardes nommées comme en 2.0 pour cette \
                                     session (le registre n'est pas modifié).",
    "The game registry cannot be used: saves are named as in 2.0 for this session (the registry is not modified).",
);

/// Banner of the launch that separated a homonym, or found the registry unusable.
pub fn identity_notice(notice: &emu_runtime::IdentityNotice, base: &str, core_id: &str) -> Message {
    let emu_runtime::IdentityNotice::Homonym {
        first,
        sram_copied,
        legacy_states,
    } = notice
    else {
        return IDENTITY_FALLBACK.into();
    };
    let base = sanitize_core_text(base);
    // An empty `first`: the game that keeps the bare name is not known (registry entry without path).
    let first = (!first.as_os_str().is_empty()).then(|| {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        short_path(first, home.as_deref().map(std::path::Path::new))
    });
    Message::new(|l| {
        let mut msg = match &first {
            Some(_) => tr!(
                l,
                "Deux jeux portent le même nom « {base} » : leurs sauvegardes sont maintenant séparées.",
                "Two games have the same name \"{base}\": their saves are now separate."
            ),
            None => tr!(
                l,
                "Un autre jeu porte déjà le nom « {base} » : les sauvegardes de celui-ci sont séparées (nom \
                 « {base} » suivi d'un numéro).",
                "Another game already has the name \"{base}\": the saves of this one are separate (name \"{base}\" \
                 followed by a number)."
            ),
        };
        if *sram_copied {
            msg.push_str(&tr!(
                l,
                " La sauvegarde du jeu a été copiée pour celui-ci.",
                " The save of the game was copied for this one."
            ));
        }
        if *legacy_states {
            let other = Tr::new("l'autre jeu", "the other game");
            let owner = first.as_deref().unwrap_or(other.get(l));
            msg.push_str(&tr!(
                l,
                " Les états antérieurs ne sont pas copiés : ils restent attachés à {owner} \
                 (states/{core_id}/{base}.state*).",
                " Earlier states are not copied: they stay with {owner} (states/{core_id}/{base}.state*)."
            ));
        }
        msg
    })
}

/// The last folder and the file name: enough to tell two files of the same name apart, without the full path. The
/// personal folder is not named: it is the name of the user.
fn short_path(path: &std::path::Path, home: Option<&std::path::Path>) -> String {
    let part = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let folder = path.parent().filter(|p| Some(*p) != home);
    let parts = [folder.and_then(part), part(path)];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    sanitize_core_text(&parts.join("/"))
}

pub fn options_inherited(base: &str) -> Message {
    let base = sanitize_core_text(base);
    Message::new(|l| {
        tr!(
            l,
            "Options du jeu reprises de « {base} » (même nom).",
            "Game options taken from \"{base}\" (same name)."
        )
    })
}

pub const STATE_CONFIRM_TITLE: Tr = Tr::new("Charger cet état ?", "Load this state?");
pub const STATE_OTHER_CONTENT_DISKS: Tr = Tr::new(
    "Cet état peut venir d'un autre fichier du même nom : le charger peut \
                                             modifier les disquettes de ce jeu.",
    "This state may come from another file with the same name: loading it may modify the disks of this game.",
);
pub const STATE_OTHER_CONTENT: Tr = Tr::new(
    "Cet état peut venir d'un autre fichier du même nom.",
    "This state may come from another file with the same name.",
);
pub const STATE_LOAD_YES: Tr = Tr::new("Oui, charger", "Yes, load");
pub const STATE_REPLACE_TITLE: Tr = Tr::new("Remplacer cet état ?", "Replace this state?");
pub const STATE_REPLACE_YES: Tr = Tr::new("Oui, remplacer", "Yes, replace");
/// Made before 8.1 by a core that writes to the paths kept in the state (ADR 0027).
pub const STATE_OTHER_DISKS: Tr = Tr::new(
    "Cet état a été fait avant la version 8.1 : le charger peut faire écrire le jeu \
                                     sur d'autres disquettes que celles de la partie, même celles d'un autre jeu.",
    "This state was made before version 8.1: loading it may make the game write to disks other than the ones in use, even those of another game.",
);

fn state_doubts(l: Lang, doubts: StateDoubts, has_disks: bool) -> String {
    let content = doubts.other_content.then_some(if has_disks {
        STATE_OTHER_CONTENT_DISKS
    } else {
        STATE_OTHER_CONTENT
    });
    let disks = doubts.other_disks.then_some(STATE_OTHER_DISKS);
    let said: Vec<&str> = content.into_iter().chain(disks).map(|t| t.get(l)).collect();
    said.join(" ")
}

pub fn state_confirm(l: Lang, confirm: &super::ConfirmLoad) -> String {
    let why = state_doubts(l, confirm.doubts, confirm.has_disks);
    tr!(l, "État {} : {why}", "State {}: {why}", confirm.slot)
}

pub fn state_replace(l: Lang, slot: u8) -> String {
    tr!(
        l,
        "État {slot} : il sera remplacé par la partie en cours.",
        "State {slot}: it will be replaced with the current game."
    )
}

/// No menu to ask in: the state is not loaded.
pub fn state_unconfirmed(doubts: StateDoubts) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "{} Chargement annulé (menu indisponible pour confirmer).",
            "{} Loading canceled (no menu to confirm it).",
            state_doubts(l, doubts, false)
        )
    })
}

pub const DISKS_ADDED: Tr = Tr::new(
    "Disquettes ajoutées (Entrée : retirer…) :",
    "Added disks (Enter: remove…):",
);
pub const DISKS_FORGET: Tr = Tr::new(
    "Retirer de la liste (la copie est gardée)",
    "Remove from the list (the copy is kept)",
);
pub const DISKS_FORGET_DELETE: Tr = Tr::new(
    "Retirer et supprimer la copie…",
    "Remove and delete the copy…",
);
pub const DISKS_FORGET_DELETE_YES: Tr = Tr::new("Oui, supprimer la copie", "Yes, delete the copy");
pub const CANCEL: Tr = Tr::new("Annuler", "Cancel");
pub const DISKS_INSERTED_REFUSED: Tr = Tr::new(
    "Cette disquette est dans le lecteur : éjectez-la d'abord pour la retirer.",
    "This disk is in the drive: eject it before removing it.",
);
pub const DISKS_LIST_FULL: Tr = Tr::new(
    "Liste pleine : retirez d'abord une disquette ajoutée.",
    "The list is full: remove an added disk first.",
);
pub const DISKS_CLEAN: Tr = Tr::new("Nettoyer les copies…", "Clean up the copies…");
pub const DISKS_CLEAN_TITLE: Tr = Tr::new("Copies non utilisées", "Unused copies");
pub const DISKS_CLEAN_INTRO: Tr = Tr::new(
    "Fichiers du dossier des copies que rien n'utilise (anciennes versions, \
                                     disquettes oubliées). Une copie peut contenir une disquette de \
                                     sauvegarde : rien n'est supprimé sans votre choix.",
    "Unused files in the folder of the copies (old versions, forgotten disks). A copy may contain a save disk: nothing is deleted unless you choose it.",
);
pub const DISKS_CLEAN_NONE: Tr = Tr::new("Aucune copie inutilisée.", "No unused copy.");
pub const DISKS_ADOPT: Tr = Tr::new("Reprendre", "Put back in the list");
pub const DISKS_CLEAN_YES: Tr = Tr::new("Oui, supprimer", "Yes, delete");
pub const STALE_PLAYLIST: Tr = Tr::new("ancienne liste .m3u", "old .m3u list");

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

pub(crate) fn format_time(l: Lang, t: Option<std::time::SystemTime>) -> String {
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(
            || Tr::new("date inconnue", "unknown date").get(l).to_owned(),
            |d| format!("{} UTC", format_unix_utc(d.as_secs())),
        )
}

/// Row of an added disk: name, size, and whether its source file is gone (the progress is in the copy).
pub fn added_disk_label(
    l: Lang,
    name: &str,
    size: u64,
    source_missing: bool,
    inserted: bool,
) -> String {
    let mut label = format!("{} — {}", sanitize_core_text(name), format_size(l, size));
    if source_missing {
        label.push_str(&tr!(
            l,
            " — fichier d'origine absent",
            " — original file missing"
        ));
    }
    if inserted {
        label.push_str(&format!(" ({})", DISKS_CURRENT.get(l)));
    }
    label
}

pub fn forget_title(l: Lang, name: &str) -> String {
    tr!(
        l,
        "Disquette ajoutée : {}",
        "Added disk: {}",
        sanitize_core_text(name)
    )
}

pub fn forget_delete_confirm(
    l: Lang,
    name: &str,
    size: u64,
    modified: Option<std::time::SystemTime>,
) -> String {
    tr!(
        l,
        "Supprimer définitivement la copie {} ({}, modifiée le {}) ? La progression enregistrée sur cette \
         disquette sera perdue ; votre fichier d'origine n'est pas touché.",
        "Permanently delete the copy {} ({}, modified on {})? The progress saved on this disk will be lost; your \
         original file is not touched.",
        sanitize_core_text(name),
        format_size(l, size),
        format_time(l, modified)
    )
}

pub fn disk_forgotten(name: &str) -> Message {
    let name = sanitize_core_text(name);
    Message::new(|l| {
        tr!(
            l,
            "Disquette retirée de la liste : {name}",
            "Disk removed from the list: {name}"
        )
    })
}

pub fn disk_copy_deleted(name: &str) -> Message {
    let name = sanitize_core_text(name);
    Message::new(|l| {
        tr!(
            l,
            "Disquette retirée, copie supprimée : {name}",
            "Disk removed, copy deleted: {name}"
        )
    })
}

pub fn disk_adopted(name: &str) -> Message {
    let name = sanitize_core_text(name);
    Message::new(|l| {
        tr!(
            l,
            "Copie reprise dans la liste : {name}",
            "Copy put back in the list: {name}"
        )
    })
}

pub fn orphan_label(
    l: Lang,
    name: &str,
    stale_playlist: bool,
    size: u64,
    modified: Option<std::time::SystemTime>,
) -> String {
    let kind = if stale_playlist {
        format!(" ({})", STALE_PLAYLIST.get(l))
    } else {
        String::new()
    };
    format!(
        "{}{kind} — {} — {}",
        sanitize_core_text(name),
        format_size(l, size),
        format_time(l, modified)
    )
}

pub fn clean_delete_button(l: Lang, count: usize) -> String {
    tr!(
        l,
        "Supprimer la sélection ({count})…",
        "Delete the selection ({count})…"
    )
}

pub fn clean_confirm(l: Lang, count: usize, bytes: u64) -> String {
    tr!(
        l,
        "Supprimer définitivement {count} fichier(s) ({}) ? Une copie peut contenir une disquette de sauvegarde.",
        "Permanently delete {count} file(s) ({})? A copy may contain a save disk.",
        format_size(l, bytes)
    )
}

pub fn copies_removed(count: usize, bytes: u64) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "{count} fichier(s) supprimé(s) ({} libérés).",
            "{count} file(s) deleted ({} freed).",
            format_size(l, bytes)
        )
    })
}

pub fn clean_failed(e: &Message) -> Message {
    Message::new(|l| {
        tr!(
            l,
            "Nettoyage impossible : {}",
            "Cannot clean up: {}",
            e.shown(l)
        )
    })
}

/// Disk operation error, with the actions the player can take for the known cases.
pub fn disk_error(e: &emu_runtime::RuntimeError) -> Message {
    use emu_runtime::RuntimeError as E;
    match e {
        E::DiskInserted => DISKS_INSERTED_REFUSED.into(),
        E::DiskListFull { .. } => DISKS_LIST_FULL.into(),
        E::DiskFull { path } => Message::new(|l| {
            tr!(
                l,
                "Disque plein : {} n'a pas pu être écrit (copie partielle supprimée).",
                "The disk is full: {} could not be written (partial copy deleted).",
                shown_file_name(path)
            )
        }),
        E::NotEnoughSpace { needed, free, .. } => not_enough_space(*needed, *free),
        other => disk_failed(&runtime_reason(other)),
    }
}

/// The file name alone: a message never shows a full path.
pub(crate) fn shown_file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| sanitize_core_line(&n.to_string_lossy()))
        .unwrap_or_default()
}

// ---- Footer, « Journal » and copyable messages (ADR 0023 §1, §3) ----------------------------------------------

pub const LOG_BUTTON: Tr = Tr::new("Journal", "Log");
pub const LOG_TITLE: Tr = Tr::new("Journal", "Log");
pub const LOG_FILTER_ERRORS: Tr = Tr::new("Erreurs", "Errors");
pub const LOG_FILTER_WARNINGS: Tr = Tr::new("Avertissements", "Warnings");
pub const LOG_FILTER_ALL: Tr = Tr::new("Tout", "All");
pub const LOG_OPEN_FOLDER: Tr = Tr::new("Ouvrir le dossier des journaux", "Open the log folder");
pub const LOG_EMPTY: Tr = Tr::new(
    "Aucun message pour ce filtre.",
    "No message for this filter.",
);
pub const LOG_HINT: Tr = Tr::new(
    "PgUp / PgDn : défiler · Échap : retour",
    "PgUp / PgDn: scroll · Esc: back",
);
pub const RECENT_MESSAGES: Tr = Tr::new("Derniers messages", "Recent messages");
pub const COPY: Tr = Tr::new("Copier", "Copy");
/// « Ranger les ROMs… » report: the whole report as plain text.
pub const COPY_REPORT: Tr = Tr::new("Copier le rapport", "Copy the report");
pub const COPIED: Tr = Tr::new("Copié", "Copied");
pub const LOG_COPY_ALL: Tr = Tr::new("Copier le journal", "Copy the log");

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
pub fn log_folder_path(l: Lang, path: &str) -> String {
    tr!(l, "Dossier des journaux : {path}", "Log folder: {path}")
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

    fn from_root(parts: &[&str]) -> std::path::PathBuf {
        let mut path = std::path::PathBuf::from(std::path::MAIN_SEPARATOR_STR);
        path.extend(parts);
        path
    }

    #[test]
    fn the_rom_folders_outside_the_data_and_the_temporary_folder_are_left_out() {
        let (data, temp) = (from_root(&["data", "emu"]), from_root(&["tmp"]));
        let roms = [from_root(&["media", "roms"]), data.join("my-roms")];
        let hidden = HiddenFolders::with_temp(&data, &roms, [temp.clone()]);
        let line = format!(
            "a {} b {} c {}",
            roms[0].join("x.zip").display(),
            roms[1].join("y.zip").display(),
            temp.join("emu-rust-content-1").join("z.lnx").display()
        );
        let shown = strip_roots_text(&line, &hidden.0, false);
        assert_eq!(shown, "a x.zip b my-roms/y.zip c emu-rust-content-1/z.lnx");
    }

    #[test]
    fn a_data_folder_inside_the_temporary_folder_keeps_its_relative_paths() {
        let temp = from_root(&["tmp"]);
        let data = temp.join("emu");
        let hidden = HiddenFolders::with_temp(&data, &[], [temp]);
        let line = format!("see {}", data.join("cores").join("x.so").display());
        let shown = strip_roots_text(&line, &hidden.0, false);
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
                "library/home_text.rs",
                include_str!("../library/home_text.rs"),
            ),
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
            ("native_text.rs", include_str!("../native_text.rs")),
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

    /// The number alone is translated: a file or a core that says « Disk 2 » keeps its name.
    #[test]
    fn a_disk_without_a_name_is_numbered_in_the_language() {
        let slot = |label: &str, path: Option<&str>| DiskSlot {
            index: 1,
            label: label.into(),
            path: path.map(Into::into),
        };
        let shown = |slot: &DiskSlot| Lang::ALL.map(|l| slot_label(l, slot));
        assert_eq!(shown(&slot("Disk 2", None)), ["Disque 2", "Disk 2"]);
        assert_eq!(shown(&slot("Disk 2", Some("/x/Disk 2.st"))), ["Disk 2"; 2]);
        assert_eq!(shown(&slot("Data", None)), ["Data"; 2]);
        assert_eq!(
            Lang::ALL.map(|l| media_inserted(l, false, &slot("Disk 2", None), 3)),
            ["Disquette 2/3 : Disque 2", "Disk 2/3: Disk 2"]
        );
    }

    #[test]
    fn kept_working_copies_are_named_without_their_folder() {
        let changed = emu_runtime::WorkDirNotice::SourceChanged {
            previous: std::path::PathBuf::from("/data/saves/hatari/Game.disks"),
        };
        for computer in [true, false] {
            let notice = work_dir_notice(&changed, computer);
            for shown in Lang::ALL.map(|l| notice.shown(l)) {
                assert!(shown.ends_with(" Game.disks"), "{shown}");
            }
        }
    }

    #[test]
    fn a_launch_without_enough_space_says_how_much_is_missing() {
        let error = emu_runtime::RuntimeError::NotEnoughSpace {
            path: "/private/saves".into(),
            needed: 3 * 1024 * 1024,
            free: 1024 * 1024,
        };
        let inserted = disk_error(&error);
        let launched = launch_error(&crate::UiError::Runtime(error));
        for message in [launched, inserted] {
            for (l, sizes) in [
                (Lang::Fr, ["3,0 Mo", "1,0 Mo"]),
                (Lang::En, ["3.0 MB", "1.0 MB"]),
            ] {
                let shown = message.shown(l);
                assert!(sizes.iter().all(|s| shown.contains(s)), "{shown}");
                assert!(!shown.contains("private"), "{shown}");
            }
        }
    }

    #[test]
    fn a_launch_error_names_the_file_without_its_folder() {
        use emu_runtime::{LibretroError as L, RuntimeError as E};
        let path = || std::path::PathBuf::from("/data/saves/hatari/Game.st");
        let source = || std::io::Error::other("no space");
        for e in [
            E::DiskFull { path: path() },
            E::Libretro(L::CoreCopy {
                path: path(),
                source: source(),
            }),
        ] {
            let error = launch_error(&crate::UiError::Runtime(e));
            for shown in Lang::ALL.map(|l| error.shown(l)) {
                assert!(
                    shown.contains("(Game.st)") || shown.contains("Game.st "),
                    "{shown}"
                );
                assert!(!shown.contains("/data"), "{shown}");
            }
        }
    }

    #[test]
    fn disk_errors_tell_what_to_do() {
        let full = emu_runtime::RuntimeError::DiskListFull {
            max: emu_runtime::MAX_MEDIA_IMAGES,
        };
        assert_eq!(disk_error(&full), DISKS_LIST_FULL.into());
        assert_eq!(
            disk_error(&emu_runtime::RuntimeError::DiskInserted),
            DISKS_INSERTED_REFUSED.into()
        );
        let other = emu_runtime::RuntimeError::InvalidMediaSet("other".into());
        let shown = disk_error(&other);
        assert!(
            shown
                .shown(Lang::Fr)
                .starts_with("Changement de disquette impossible : ")
        );
        assert!(shown.log().starts_with("Cannot change the disk: "));
    }

    #[test]
    fn the_personal_folder_is_not_named() {
        let home = std::path::Path::new("/home/someone");
        let short = |path: &str| short_path(std::path::Path::new(path), Some(home));
        assert_eq!(short("/home/someone/Game.st"), "Game.st");
        assert_eq!(short("/home/someone/st/Game.st"), "st/Game.st");
        assert_eq!(short("/games/Game.st"), "games/Game.st");
    }

    #[test]
    fn the_detail_of_a_runtime_error_names_no_folder() {
        use emu_runtime::{LibretroError as L, RuntimeError as E};
        let path = || std::path::PathBuf::from("/private/saves/Game.srm");
        let io = |text: &str| std::io::Error::other(text.to_owned());
        for e in [
            E::Io {
                path: path(),
                source: io("no space"),
            },
            E::Archive {
                path: path(),
                message: "bad".into(),
            },
            E::RemovalRefused {
                path: path(),
                reason: "in use".into(),
            },
            E::Libretro(L::Load {
                path: path(),
                source: Box::new(io("/private/saves/Game.srm: not a library")),
            }),
        ] {
            let said = runtime_detail(&e);
            assert!(said.contains("Game.srm"), "{said}");
            assert!(!said.contains("private"), "{said}");
        }
    }

    #[test]
    fn identity_banners() {
        use emu_runtime::IdentityNotice;
        let homonym = IdentityNotice::Homonym {
            first: "/jeux/a/Game.st".into(),
            sram_copied: true,
            legacy_states: true,
        };
        let shown = |notice| {
            let message = identity_notice(notice, "Game", "hatari");
            message.shown(Lang::Fr).to_owned()
        };
        let msg = shown(&homonym);
        assert!(
            msg.contains("Deux jeux portent le même nom « Game »"),
            "{msg}"
        );
        assert!(msg.contains("copiée"), "{msg}");
        assert!(
            msg.contains("ne sont pas copiés")
                && msg.contains(" a/Game.st ")
                && !msg.contains("/jeux")
        );
        assert!(msg.contains("states/hatari/Game.state*"), "{msg}");
        let plain = IdentityNotice::Homonym {
            first: "/x".into(),
            sram_copied: false,
            legacy_states: false,
        };
        let msg = shown(&plain);
        assert!(!msg.contains("copiée") && !msg.contains("états"), "{msg}");
        let unknown = IdentityNotice::Homonym {
            first: std::path::PathBuf::new(),
            sram_copied: false,
            legacy_states: true,
        };
        let msg = shown(&unknown);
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
            IDENTITY_FALLBACK.into()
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
            // A sentence that does not say why is followed by the cause.
            let cause = match &e {
                E::RemovalRefused { .. } => "not a regular file",
                E::Libretro(_) => "no game is loaded",
                E::Gl(_) => "shader",
                E::Archive { .. } => "invalid Zip archive",
                E::InvalidLaunch(_) => "line break",
                E::InvalidMediaSet(_) => "not a working-copy folder",
                _ => "",
            };
            let english = e.to_string();
            for shown in [
                disk_error(&e),
                preparation_error(&e),
                clean_failed(&runtime_reason(&e)),
            ] {
                let shown = shown.shown(Lang::Fr);
                assert!(shown.contains(cause), "{shown}");
                if cause.is_empty() {
                    assert!(!shown.contains(&english), "{shown}");
                }
                assert!(!shown.contains("/x/"), "{shown}");
            }
        }
    }

    #[test]
    fn a_vague_sentence_is_followed_by_the_cause_without_a_folder() {
        use emu_runtime::RuntimeError as E;
        let archive = from_root(&["my roms", "Jeu.zip"]);
        let cases = [
            (
                E::Archive {
                    path: archive.clone(),
                    message: "Password required to decrypt file".into(),
                },
                "Jeu.zip : archive illisible. Cause : Password required to decrypt file",
            ),
            (
                E::InvalidLaunch("at most 64 characters".into()),
                "commande de lancement non valide. Cause : at most 64 characters",
            ),
            (
                E::InvalidMediaSet("Jeu.st is not a file".into()),
                "cette liste de disquettes n'est pas utilisable. Cause : Jeu.st is not a file",
            ),
        ];
        let said = cases
            .each_ref()
            .map(|(e, _)| runtime_reason(e).shown(Lang::Fr).to_owned());
        assert_eq!(said, cases.each_ref().map(|(_, expected)| *expected));
        assert!(!runtime_detail(&cases[0].0).contains("my roms"));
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
            pad_mode_row(Lang::Fr, true).contains("DualShock")
                && pad_mode_row(Lang::Fr, false).contains("Numérique")
        );
        assert_eq!(
            memory_card_adopted("swanstation").shown(Lang::Fr),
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
