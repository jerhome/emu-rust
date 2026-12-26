//! Labels of the embedded data files, written in the two languages of the interface (ADR 0028). This crate does not
//! know which one is shown: the caller picks.

use serde::Deserialize;

/// A label in French and in English: `{ fr = "…", en = "…" }` in the data files. Reading one with a language missing
/// or blank is an error.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawText")]
pub struct LocalizedText {
    pub fr: String,
    pub en: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawText {
    fr: String,
    en: String,
}

impl TryFrom<RawText> for LocalizedText {
    type Error = &'static str;

    fn try_from(raw: RawText) -> Result<Self, Self::Error> {
        if raw.fr.trim().is_empty() || raw.en.trim().is_empty() {
            return Err("empty text in one language");
        }
        Ok(Self {
            fr: raw.fr,
            en: raw.en,
        })
    }
}

impl LocalizedText {
    pub fn new(fr: impl Into<String>, en: impl Into<String>) -> Self {
        Self {
            fr: fr.into(),
            en: en.into(),
        }
    }

    /// A text that is the same in both languages (a name, a file).
    pub fn same(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            fr: text.clone(),
            en: text,
        }
    }

    /// The same change made to both versions.
    pub fn map(&self, change: impl Fn(&str) -> String) -> Self {
        Self {
            fr: change(&self.fr),
            en: change(&self.en),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Deserialize)]
    struct Holder {
        label: LocalizedText,
    }

    #[test]
    fn both_languages_are_required() {
        let ok: Holder = toml::from_str("label = { fr = \"libre\", en = \"free\" }").unwrap();
        assert_eq!(ok.label, LocalizedText::new("libre", "free"));
        for bad in [
            "label = \"libre\"",
            "label = { fr = \"libre\" }",
            "label = { en = \"free\" }",
            "label = { fr = \"libre\", en = \" \" }",
            "label = { fr = \"libre\", en = \"free\", de = \"frei\" }",
        ] {
            assert!(toml::from_str::<Holder>(bad).is_err(), "{bad}");
        }
    }
}
