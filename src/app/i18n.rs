//! Desktop messages only. Keys are the original Chinese UI copy. Lookups
//! never inspect user documents, paths, search results or Markdown exports.
mod engine;
pub(super) use engine::{ErrorChain, diagnostic, error_chain};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    collections::HashMap,
    fmt::{Display, Write},
    sync::LazyLock,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Language {
    En,
    Ja,
    Ko,
    Fr,
    De,
    It,
    Uk,
    #[default]
    #[serde(other)]
    Zh,
}

impl Language {
    pub(super) const ALL: [Self; 8] = [
        Self::Zh,
        Self::En,
        Self::Ja,
        Self::Ko,
        Self::Fr,
        Self::De,
        Self::It,
        Self::Uk,
    ];

    pub(super) fn native_name(self) -> &'static str {
        match self {
            Self::Zh => "简体中文",
            Self::En => "English",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::Fr => "Français",
            Self::De => "Deutsch",
            Self::It => "Italiano",
            Self::Uk => "Українська",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag.split(['-', '_', '.', '@']).next()?;
        Some(match primary.to_ascii_lowercase().as_str() {
            "zh" => Self::Zh,
            "en" => Self::En,
            "ja" => Self::Ja,
            "ko" => Self::Ko,
            "fr" => Self::Fr,
            "de" => Self::De,
            "it" => Self::It,
            "uk" => Self::Uk,
            _ => return None,
        })
    }

    pub(super) fn system() -> Self {
        sys_locale::get_locales()
            .find_map(|s| Self::from_tag(&s))
            .unwrap_or(Self::En)
    }

    /// A frame borrows its app's locale. Nested rendering and tests don't
    /// overwrite the language of other windows, workers or tests.
    #[must_use]
    pub(super) fn enter(self) -> impl Drop {
        struct Restore(Language);
        impl Drop for Restore {
            fn drop(&mut self) {
                ACTIVE.set(self.0);
            }
        }
        Restore(ACTIVE.replace(self))
    }
}

thread_local! {
    static ACTIVE: Cell<Language> = const { Cell::new(Language::Zh) };
}

/// Capture the initiating UI language before dispatching a file or media job.
pub(super) fn worker<T>(f: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let language = ACTIVE.get();
    move || {
        let _guard = language.enter();
        f()
    }
}

// Column order in each row is zh, en, ja, ko, fr, de, it, uk. Keep the
// original string as the key and allow arguments to move in translations.
const CATALOGS: &[&str] = &[
    include_str!("i18n/actions.json"),
    include_str!("i18n/chrome.json"),
    include_str!("i18n/commands.json"),
    include_str!("i18n/conversion.json"),
    include_str!("i18n/desktop.json"),
    include_str!("i18n/editor.json"),
    include_str!("i18n/examples.json"),
    include_str!("i18n/files.json"),
    include_str!("i18n/math.json"),
    include_str!("i18n/media.json"),
    include_str!("i18n/preferences.json"),
    include_str!("i18n/review.json"),
    include_str!("i18n/search.json"),
    include_str!("i18n/templates.json"),
    include_str!("i18n/volumes.json"),
];
const ENGINE_CATALOGS: &[&str] = &[
    include_str!("i18n/conversion_notes.json"),
    include_str!("i18n/decoding.json"),
    include_str!("i18n/diagnostics.json"),
    include_str!("i18n/documents.json"),
    include_str!("i18n/graphics.json"),
    include_str!("i18n/network.json"),
    include_str!("i18n/pdf.json"),
    include_str!("i18n/updates.json"),
    include_str!("i18n/validation.json"),
];
type Catalog = HashMap<String, [String; 7]>;
static MESSAGES: LazyLock<Catalog> = LazyLock::new(|| catalog(CATALOGS));
static ENGINE: LazyLock<Catalog> = LazyLock::new(|| catalog(ENGINE_CATALOGS));

fn catalog(files: &[&str]) -> Catalog {
    let mut table = Catalog::new();
    for file in files {
        let rows: Vec<[String; 8]> =
            serde_json::from_str(file).expect("invalid UI message catalog");
        for [key, en, ja, ko, fr, de, it, uk] in rows {
            assert!(
                table.insert(key, [en, ja, ko, fr, de, it, uk]).is_none(),
                "duplicate UI message"
            );
        }
    }
    table
}

pub(super) fn tr(key: &'static str) -> &'static str {
    let language = ACTIVE.get();
    if language == Language::Zh {
        return key;
    }
    MESSAGES
        .get(key)
        .or_else(|| ENGINE.get(key))
        .map_or(key, |row| &row[language as usize])
}

fn format_message(template: &str, values: &[&dyn Display]) -> String {
    let mut result = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some((prefix, tail)) = rest.split_once('{') {
        result.push_str(prefix);
        let (index, next) = tail.split_once('}').expect("unclosed message slot");
        let i = index.parse::<usize>().expect("invalid message slot");
        write!(&mut result, "{}", values[i]).unwrap();
        rest = next;
    }
    result.push_str(rest);
    result
}

pub(super) fn message(key: &'static str, values: &[&dyn Display]) -> String {
    format_message(tr(key), values)
}

macro_rules! tr {
    ($key:expr) => {
        $crate::app::i18n::tr($key)
    };
}

macro_rules! msg {
    ($key:literal, $($value:expr),+ $(,)?) => {
        $crate::app::i18n::message($key, &[$(&$value as &dyn std::fmt::Display),+])
    };
}

#[cfg(test)]
mod tests;
