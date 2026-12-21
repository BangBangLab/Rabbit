//! Command palette state. Catalog and shortcut metadata are shared by the desktop UI.
use super::{Cmd, Preferences, Tab};

pub(super) mod catalog;
mod palette;
mod search;
pub(super) mod shortcuts;

pub(super) struct Context<'a> {
    pub tab: &'a Tab,
    pub prefs: &'a Preferences,
    pub loads_images: bool,
}

struct Choice {
    icon: &'static str,
    label: String,
    hint: String,
    cmd: Cmd,
}

pub struct Commands {
    query: String,
    heading: bool,
    language: Option<(u64, u64)>,
    focus: bool,
    selected: usize,
}
impl Commands {
    pub fn new(heading: bool) -> Self {
        Self {
            query: String::new(),
            heading,
            language: None,
            focus: true,
            selected: 0,
        }
    }
    pub fn code(tab: u64, revision: u64) -> Self {
        Self {
            language: Some((tab, revision)),
            ..Self::new(false)
        }
    }
}
