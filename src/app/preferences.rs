//! User preferences. Missing keys are filled from defaults for older files.
use anyhow::Result;
use rabbit_markdown::{
    convert,
    storage::{self, Stamp},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub language: super::i18n::Language,
    pub dark: bool,
    pub color_theme: super::theme::ColorTheme,
    pub sidebar: bool,
    pub toolbar: bool,
    #[serde(alias = "wide", deserialize_with = "super::width::Width::read")]
    pub body_width: super::width::Width,
    pub line_nums: bool,
    pub zoom: u16,
    pub sidebar_width: f32,
    pub recent: Vec<PathBuf>,
    pub history: super::resume::History,
    pub guide: bool,
    pub recovery: bool,
    pub auto_pairs: bool,
    pub rich_paste: bool,
    pub remote_images: bool,
    pub check_updates: bool,
    pub ignored_update: Option<String>,
    pub pdf: convert::pdf::PdfSettings,
    pub slash: bool,
    pub math_help: bool,
    pub selection_tools: bool,
    pub default_editor_prompt_seen: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Default::default(),
            dark: false,
            color_theme: Default::default(),
            sidebar: true,
            toolbar: true,
            body_width: Default::default(),
            line_nums: true,
            zoom: 100,
            sidebar_width: 228.,
            recent: vec![],
            history: Default::default(),
            guide: true,
            recovery: true,
            auto_pairs: true,
            rich_paste: true,
            remote_images: false,
            check_updates: true,
            ignored_update: None,
            pdf: convert::pdf::PdfSettings::default(),
            slash: true,
            math_help: true,
            selection_tools: true,
            default_editor_prompt_seen: false,
        }
    }
}
impl Preferences {
    pub fn palette(&self) -> super::theme::Palette {
        self.color_theme.palette(self.dark)
    }

    fn path() -> PathBuf {
        storage::config_dir().join("preferences.json")
    }
    pub fn load() -> Self {
        let mut prefs: Self = std::fs::read(Self::path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| Self {
                language: super::i18n::Language::system(),
                ..Self::default()
            });
        prefs.zoom = prefs.zoom.clamp(70, 220);
        prefs.sidebar_width = prefs.sidebar_width.clamp(186., 385.);
        prefs.recent.truncate(16);
        prefs.sanitize_history();
        if prefs.pdf.validate().is_err() {
            prefs.pdf = Default::default();
        }
        prefs
    }
    pub fn store(&self) -> Result<()> {
        let path = Self::path();
        std::fs::create_dir_all(storage::parent(&path))?;
        storage::atomic_write(&path, Stamp::read(&path), |w| {
            serde_json::to_writer_pretty(w, self)?;
            Ok(())
        })?;
        Ok(())
    }
}
