//! The two languages of the interface (ADR 0028, contract: `docs/design/v8.2-langue.md`).
//!
//! Every text is written with its French and its English version side by side: [`Tr`] without parameters, [`tr!`] with
//! some. A missing version does not compile, and no version stands for the other. The language is a value handed to the
//! texts, never a global of the process: tests in both languages run side by side.

use emu_assets::LocalizedText;
use serde::{Deserialize, Deserializer, Serialize};

use crate::{Config, DataDirs};

/// Language of the interface. Not the one of the system, which the emulated machines follow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Fr,
    En,
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::Fr, Self::En];

    /// Written in the language itself, whatever the one of the interface.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fr => "Français",
            Self::En => "English",
        }
    }

    /// On the footer button, where the name does not fit.
    pub(crate) const fn short_name(self) -> &'static str {
        match self {
            Self::Fr => "FR",
            Self::En => "EN",
        }
    }

    pub(crate) const fn other(self) -> Self {
        match self {
            Self::Fr => Self::En,
            Self::En => Self::Fr,
        }
    }

    /// Value of `[ui] language`.
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "fr" => Some(Self::Fr),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    /// Language of a new installation: French for a French system (`fr`, `fr-CA`, `fr_FR.UTF-8`) or an unknown one
    /// (`None`, empty, `C`, `POSIX`, `und`), English for any other.
    pub fn of_system(locale: Option<&str>) -> Self {
        let tag = locale.unwrap_or_default().trim().to_ascii_lowercase();
        match tag.split(['-', '_', '.', '@']).next().unwrap_or_default() {
            "" | "c" | "posix" | "und" | "fr" => Self::Fr,
            _ => Self::En,
        }
    }

    /// The version of a label of the data files to show.
    pub fn pick(self, text: &LocalizedText) -> &str {
        match self {
            Self::Fr => &text.fr,
            Self::En => &text.en,
        }
    }
}

/// `[ui] language`: a value this version does not know counts as absent, it must not lock the configuration.
pub(crate) fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Lang>, D::Error> {
    let value = toml::Value::deserialize(d)?;
    let lang = value.as_str().and_then(Lang::from_code);
    if lang.is_none() {
        tracing::warn!("[ui] language: unknown value ignored");
    }
    Ok(lang)
}

/// A text without parameters. Neither `Display` nor `Into<WidgetText>`: it cannot be shown without choosing a
/// language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tr {
    fr: &'static str,
    en: &'static str,
}

impl Tr {
    /// In a `const`, an empty version does not compile.
    pub const fn new(fr: &'static str, en: &'static str) -> Self {
        assert!(!fr.is_empty() && !en.is_empty());
        Self { fr, en }
    }

    /// The same text in both languages, on purpose (« Start / Select », « Cores »).
    pub const fn same(text: &'static str) -> Self {
        Self::new(text, text)
    }

    pub const fn get(self, lang: Lang) -> &'static str {
        match lang {
            Lang::Fr => self.fr,
            Lang::En => self.en,
        }
    }
}

/// `tr!(lang, "français {x}", "English {x}")`: a `String`, with the rules of `format!`. Arguments after the two texts
/// are shared by both; one that a version does not use does not compile.
macro_rules! tr {
    ($lang:expr, $fr:literal, $en:literal $(, $($arg:tt)*)?) => {
        match $lang {
            $crate::lang::Lang::Fr => format!($fr $(, $($arg)*)?),
            $crate::lang::Lang::En => format!($en $(, $($arg)*)?),
        }
    };
}
pub(crate) use tr;

/// A message made where the language is not known, or that also goes to the Journal: the screen gets
/// [`Message::shown`], the Journal and the terminal [`Message::log`]. No `Display`, for the same reason as [`Tr`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    fr: String,
    en: String,
}

impl Message {
    /// `text` is called once for each language: `Message::new(|l| text::state_save_failed(l, slot, &e))`.
    pub fn new(text: impl Fn(Lang) -> String) -> Self {
        Self {
            fr: text(Lang::Fr),
            en: text(Lang::En),
        }
    }

    /// The same text in both languages, on purpose: a file name, a cause, what a core says.
    pub fn same(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            fr: text.clone(),
            en: text,
        }
    }

    /// `None` when `text` has nothing to say.
    pub(crate) fn try_new(text: impl Fn(Lang) -> Option<String>) -> Option<Self> {
        Some(Self {
            fr: text(Lang::Fr)?,
            en: text(Lang::En)?,
        })
    }

    pub fn shown(&self, lang: Lang) -> &str {
        match lang {
            Lang::Fr => &self.fr,
            Lang::En => &self.en,
        }
    }

    /// Always English.
    pub fn log(&self) -> &str {
        &self.en
    }

    /// The same change made to both versions (folders left out of the paths).
    pub fn map(&self, change: impl Fn(&str) -> String) -> Self {
        Self {
            fr: change(&self.fr),
            en: change(&self.en),
        }
    }
}

impl From<Tr> for Message {
    fn from(text: Tr) -> Self {
        Self::new(|l| text.get(l).to_owned())
    }
}

/// The `s` of a plural: `tr!(l, "{n} erreur{s}", "{n} error{s}", s = plural(l, n))`. Zero is singular in French, plural in
/// English.
pub fn plural(lang: Lang, n: u64) -> &'static str {
    let one = match lang {
        Lang::Fr => n < 2,
        Lang::En => n == 1,
    };
    if one { "" } else { "s" }
}

fn context_id() -> egui::Id {
    egui::Id::unique("interface-language")
}

/// Called at the root of every frame, before anything is drawn; the source is [`Config::language`].
pub fn set(ctx: &egui::Context, lang: Lang) {
    ctx.data_mut(|d| d.insert_temp(context_id(), lang));
}

/// Language of the frame being drawn, for the functions that have a `Ui` or a `Context`. French when [`set`] was never
/// called on this context.
pub fn of(ctx: &egui::Context) -> Lang {
    ctx.data(|d| d.get_temp(context_id())).unwrap_or_default()
}

/// Language of the system (`fr-FR`), `None` when unknown. Called by `emu-app` only: everything else receives it.
pub fn system_locale() -> Option<String> {
    sys_locale::get_locale()
}

/// Sets `config.ui.language` when it is absent: French if emu-rust was already installed (`dirs.config_file`, even
/// unreadable, or `dirs.library_db` is there; a doubt counts as there), else [`Lang::of_system`]. Writes nothing.
/// To be called after the last reading of the configuration and before anything creates one of these two files.
pub fn settle_language(dirs: &DataDirs, config: &mut Config, system_locale: Option<&str>) {
    if config.ui.language.is_none() {
        config.ui.language = Some(if already_installed(dirs) {
            Lang::Fr
        } else {
            Lang::of_system(system_locale)
        });
    }
}

/// `config.toml` or `library.sqlite` is there; a doubt (unreadable folder…) counts as there.
pub(crate) fn already_installed(dirs: &DataDirs) -> bool {
    [&dirs.config_file, &dirs.library_db].iter().any(|path| {
        !matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACK: Tr = Tr::new("Retour", "Back");

    fn saved(lang: Lang, slot: u8) -> String {
        tr!(lang, "État {slot} sauvegardé.", "State {slot} saved.")
    }

    fn failed(lang: Lang, slot: u8, cause: &str) -> String {
        tr!(
            lang,
            "{} Cause : {cause}",
            "{} Cause: {cause}",
            saved(lang, slot)
        )
    }

    #[test]
    fn each_language_gives_its_own_version() {
        assert_eq!(BACK.get(Lang::Fr), "Retour");
        assert_eq!(BACK.get(Lang::En), "Back");
        assert_eq!(saved(Lang::Fr, 2), "État 2 sauvegardé.");
        assert_eq!(
            failed(Lang::En, 2, "disk full"),
            "State 2 saved. Cause: disk full"
        );
    }

    #[test]
    fn zero_is_plural_in_english_only() {
        let errors = |l, n| tr!(l, "{n} erreur{s}", "{n} error{s}", s = plural(l, n));
        assert_eq!(
            [0, 1, 2].map(|n| errors(Lang::Fr, n)),
            ["0 erreur", "1 erreur", "2 erreurs"]
        );
        assert_eq!(
            [0, 1, 2].map(|n| errors(Lang::En, n)),
            ["0 errors", "1 error", "2 errors"]
        );
    }

    #[test]
    fn a_message_is_english_in_the_journal() {
        let m = Message::new(|l| failed(l, 1, "/data/x"));
        let m = m.map(|t| t.replace("/data/", ""));
        assert_eq!(m.shown(Lang::Fr), "État 1 sauvegardé. Cause : x");
        assert_eq!(m.log(), "State 1 saved. Cause: x");
        assert_eq!(m.shown(Lang::En), m.log());
        assert_eq!(Message::from(BACK).shown(Lang::Fr), "Retour");
    }

    /// Contract §4, without a file.
    #[test]
    fn a_new_installation_follows_the_system() {
        for (locale, expected) in [
            (Some("fr"), Lang::Fr),
            (Some("fr-FR"), Lang::Fr),
            (Some("fr-CA"), Lang::Fr),
            (Some("fr_FR.UTF-8"), Lang::Fr),
            (Some("FR_be@euro"), Lang::Fr),
            (None, Lang::Fr),
            (Some(""), Lang::Fr),
            (Some("C"), Lang::Fr),
            (Some("C.UTF-8"), Lang::Fr),
            (Some("POSIX"), Lang::Fr),
            (Some("und"), Lang::Fr),
            (Some("en-US"), Lang::En),
            (Some("en_GB.UTF-8"), Lang::En),
            (Some("de-DE"), Lang::En),
            (Some("ja"), Lang::En),
            // Frisian and Filipino start like French.
            (Some("fy-NL"), Lang::En),
            (Some("fro"), Lang::En),
        ] {
            assert_eq!(Lang::of_system(locale), expected, "{locale:?}");
            let tmp = tempfile::tempdir().unwrap();
            let dirs = DataDirs::under(tmp.path());
            let mut config = Config::default();
            settle_language(&dirs, &mut config, locale);
            assert_eq!(config.ui.language, Some(expected), "{locale:?}");
            assert!(!dirs.config_file.exists(), "nothing is written");
        }
    }

    #[test]
    fn an_existing_installation_stays_in_french() {
        let settled = |create: &dyn Fn(&DataDirs)| {
            let tmp = tempfile::tempdir().unwrap();
            let dirs = DataDirs::under(tmp.path());
            create(&dirs);
            let mut config = Config::load_or_default(&dirs.config_file);
            settle_language(&dirs, &mut config, Some("en-US"));
            config.ui.language
        };
        let file = |path: &std::path::Path, content: &str| std::fs::write(path, content).unwrap();
        assert_eq!(settled(&|_| {}), Some(Lang::En));
        let of_81 = "[ui]\nwizard_done = true\n";
        assert_eq!(settled(&|d| file(&d.config_file, of_81)), Some(Lang::Fr));
        assert_eq!(
            settled(&|d| file(&d.config_file, "= broken")),
            Some(Lang::Fr)
        );
        assert_eq!(settled(&|d| file(&d.library_db, "")), Some(Lang::Fr));
        // Something else under this name: not a new installation either.
        assert_eq!(
            settled(&|d| std::fs::create_dir(&d.config_file).unwrap()),
            Some(Lang::Fr)
        );
    }

    #[test]
    fn a_known_language_is_not_settled_again() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = DataDirs::under(tmp.path());
        std::fs::write(&dirs.config_file, "[ui]\nlanguage = \"en\"\n").unwrap();
        let mut config = Config::load(&dirs.config_file).unwrap();
        settle_language(&dirs, &mut config, Some("fr-FR"));
        assert_eq!(config.ui.language, Some(Lang::En));
    }

    #[test]
    fn each_egui_context_has_its_language() {
        let (a, b) = (egui::Context::default(), egui::Context::default());
        set(&a, Lang::En);
        assert_eq!((of(&a), of(&b)), (Lang::En, Lang::Fr));
        set(&a, Lang::Fr);
        assert_eq!(of(&a), Lang::Fr);
    }
}
