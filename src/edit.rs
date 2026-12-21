//! Editing commands shared by live preview and source mode.
use crate::{
    buffer::{Buffer, Line},
    syntax::{self, Prefix, Structure},
};
use std::time::Instant;

mod batch;
mod change;
mod code;
mod format;
mod history;
mod indexing;
mod inline;
mod links;
mod lists;
mod navigation;
mod paragraph;
mod sections;
mod selection;
pub mod table;
pub mod tex;
mod visual;
mod writing;

pub use crate::syntax::Section;
pub use batch::{PendingEdits, PreparedEdits};
use change::Change;
pub use format::Format;
pub use links::LinkDraft;
pub use navigation::{Destination, Navigation};
pub use selection::Selection;
pub use table::{Alignment, TableAction};
pub use writing::LineCommand;

/// Maps built-in placeholder strings only. User selections never pass through this function.
pub type Placeholder = fn(&'static str) -> &'static str;

pub struct Editor {
    pub buf: Buffer,
    pub sel: Selection,
    pub syntax: Structure,
    pub indexed_full: bool,
    pub newline: &'static str,
    pub revision: u64,
    pub navigation: Navigation,
    pairs: Vec<writing::Pair>,
    fields: Vec<tex::Fields>,
    visual: Option<visual::Visual>,
    history: history::History,
    last: Option<(Instant, Change, usize)>,
    scanning: Option<indexing::ScanJournal>,
}

impl Editor {
    pub fn new(buf: Buffer, newline: &'static str, clean: bool) -> Self {
        let syntax = Structure::initial(&buf);
        let indexed_full = buf.len() <= syntax::FOREGROUND;
        let saved = clean.then(|| buf.clone());
        Self {
            buf,
            sel: Selection::default(),
            syntax,
            indexed_full,
            newline,
            revision: 0,
            history: history::History::new(saved),
            last: None,
            scanning: None,
            navigation: Navigation::default(),
            pairs: Vec::new(),
            fields: vec![],
            visual: None,
        }
    }
    pub fn text(s: impl Into<String>) -> Self {
        let s = s.into();
        let newline = crate::storage::line_ending(s.as_bytes());
        Self::new(Buffer::new(s), newline, true)
    }
}
