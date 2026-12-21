//! File extensions accepted by the desktop importer and the CLI.
use anyhow::{Result, bail};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Word,
    Pdf,
    Latex,
    Html,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Word => "docx",
            Self::Pdf => "pdf",
            Self::Latex => "tex",
            Self::Html => "html",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Word => "Word",
            Self::Pdf => "PDF",
            Self::Latex => "LaTeX",
            Self::Html => "HTML",
        }
    }
    pub fn from_path(path: &Path) -> Result<Self> {
        Ok(match ext(path).as_str() {
            "docx" => Self::Word,
            "pdf" => Self::Pdf,
            "tex" | "latex" => Self::Latex,
            "html" | "htm" => Self::Html,
            "md" | "markdown" | "mdown" | "txt" | "mkd" => Self::Markdown,
            _ => bail!("请选择 .md、.docx、.pdf、.tex 或 .html 格式。"),
        })
    }
}
pub fn ext(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
pub const TEXT_INPUTS: &[&str] = &["md", "markdown", "mdown", "mkd", "txt"];
pub const DOCUMENT_INPUTS: &[&str] = &[
    "pdf", "docx", "doc", "docm", "odt", "tex", "latex", "html", "htm", "epub",
];
pub const SHEET_INPUTS: &[&str] = &["csv", "tsv", "xlsx", "xlsm", "xlsb", "xls", "ods"];
pub const PRESENTATION_INPUTS: &[&str] = &["pptx", "pptm", "odp"];
pub const OCR_INPUTS: &[&str] = &["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff"];
const IMPORT_GROUPS: &[&[&str]] = &[
    DOCUMENT_INPUTS,
    SHEET_INPUTS,
    PRESENTATION_INPUTS,
    OCR_INPUTS,
];

pub fn all_inputs() -> Vec<&'static str> {
    TEXT_INPUTS
        .iter()
        .copied()
        .chain(IMPORT_GROUPS.iter().flat_map(|g| g.iter().copied()))
        .collect()
}
pub fn needs_import(path: &Path) -> bool {
    is_import_extension(&ext(path))
}
pub(super) fn is_import_extension(extension: &str) -> bool {
    IMPORT_GROUPS.iter().any(|group| group.contains(&extension))
}
