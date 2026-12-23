//! Import and export with native Rust codecs. All conversion takes place on
//! snapshots, so it cannot race with typing or overwrite a source document.
mod archive;
pub mod clipboard;
mod data;
mod export;
mod fax;
mod format;
mod html;
mod import;
pub mod job;
mod latex;
mod normalize;
mod package;
pub mod pdf;
mod pool;
mod prepare;
mod read_pdf;
mod scans;
pub mod volumes;
mod word;

pub use export::{LAYOUT_LIMIT, export, export_buffer, export_with_stamp};
pub use format::{
    DOCUMENT_INPUTS, Format, OCR_INPUTS, PRESENTATION_INPUTS, SHEET_INPUTS, TEXT_INPUTS,
    all_inputs, ext, needs_import,
};
pub(crate) use html::math_from_html;
pub use import::{Imported, import};
pub use normalize::normalize;
use normalize::{code_block, normalize_for, table_delimiter, word_cleanup};

pub fn safe_link(s: &str) -> bool {
    if s.len() > 8192 || s.trim() != s || s.chars().any(char::is_control) {
        return false;
    }
    let url = s.to_ascii_lowercase();
    url.starts_with("https://")
        || url.starts_with("http://")
        || url.starts_with("mailto:")
        || url.starts_with('#')
}
