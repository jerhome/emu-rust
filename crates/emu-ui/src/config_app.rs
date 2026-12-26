//! `[app]` table: settings of the application itself.

use serde::{Deserialize, Serialize};

use crate::lang::{Lang, lenient};

/// `[app]`. Not written while default.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Show the terminal (Windows: console build; elsewhere: stderr log). Read at start-up by `emu-app`.
    pub show_terminal: bool,
    /// Unknown keys, written back unchanged.
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl AppConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// `[ui]`: interface state. Not written while default (an install that never ran the wizard keeps its file).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    /// The first-run wizard was finished or left (design v7.3 §4).
    pub wizard_done: bool,
    /// Language of the interface (`"fr"` | `"en"`, ADR 0028). Absent: not chosen yet (`lang::settle_language`).
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub language: Option<Lang>,
    /// The bottom pane of the library is reduced to one line (8.3).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pane_folded: bool,
    /// Unknown keys, written back unchanged.
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl UiConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn default_is_not_written() {
        let c = crate::Config::default();
        assert!(c.app.is_default());
        assert!(!toml::to_string(&c).unwrap().contains("[app]"));
    }

    #[test]
    fn show_terminal_round_trips() {
        let mut c = crate::Config::default();
        c.app.show_terminal = true;
        let text = toml::to_string(&c).unwrap();
        let back: crate::Config = toml::from_str(&text).unwrap();
        assert!(back.app.show_terminal);
    }

    #[test]
    fn wizard_done_is_written_only_when_set() {
        let mut c = crate::Config::default();
        assert!(!toml::to_string(&c).unwrap().contains("[ui]"));
        c.ui.wizard_done = true;
        let text = toml::to_string(&c).unwrap();
        assert!(text.contains("[ui]"));
        let back: crate::Config = toml::from_str(&text).unwrap();
        assert!(back.ui.wizard_done);
    }

    #[test]
    fn the_folded_pane_is_written_only_when_set() {
        let mut c = crate::Config::default();
        c.ui.wizard_done = true;
        assert!(!toml::to_string(&c).unwrap().contains("pane_folded"));
        c.ui.pane_folded = true;
        let text = toml::to_string(&c).unwrap();
        let back: crate::Config = toml::from_str(&text).unwrap();
        assert!(back.ui.pane_folded);
    }

    #[test]
    fn the_language_is_written_once_known_and_an_unknown_one_locks_nothing() {
        use crate::Lang;
        let mut c = crate::Config::default();
        assert_eq!((c.ui.language, c.language()), (None, Lang::Fr));
        c.ui.language = Some(Lang::En);
        let text = toml::to_string(&c).unwrap();
        assert!(text.contains("language = \"en\""));
        let back: crate::Config = toml::from_str(&text).unwrap();
        assert_eq!(back.language(), Lang::En);
        for bad in ["\"de\"", "3"] {
            let text = format!("[ui]\nwizard_done = true\nlanguage = {bad}\n");
            let c: crate::Config = toml::from_str(&text).unwrap();
            assert!(c.ui.wizard_done);
            assert_eq!(c.ui.language, None, "{bad}");
        }
    }
}
