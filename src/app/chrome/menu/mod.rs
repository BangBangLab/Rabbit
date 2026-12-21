//! Menus select commands and provide context-specific labels and checked states.
use crate::app::{Cmd, Menu, OpenMenu, Rabbit, commands::catalog::Definition};

mod editing;
mod file;
mod popup;
mod settings;

struct Entry {
    name: String,
    icon: &'static str,
    hint: &'static str,
    action: Cmd,
    checked: bool,
}
impl Entry {
    fn new(icon: &'static str, name: impl Into<String>, hint: &'static str, action: Cmd) -> Self {
        Self {
            name: name.into(),
            icon,
            hint,
            action,
            checked: false,
        }
    }
    fn command(item: Definition, name: &str) -> Self {
        Self::new(item.icon, name, item.cmd.shortcut(), item.cmd)
    }

    fn on(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }
}

impl Rabbit {
    fn entries(&self, menu: OpenMenu) -> Vec<Entry> {
        let tab = self.tab();
        match menu.kind {
            Menu::OpenAs => file::open_as(),
            Menu::Encoding => file::encoding(tab),
            Menu::File => file::documents(menu.at, self.session.active_index()),
            Menu::More => file::more(menu.at, self.session.active_index(), tab.split.is_some()),
            Menu::Export | Menu::Excerpt => file::export(self, menu),
            Menu::Settings => settings::preferences(&self.prefs, tab),
            Menu::Context => editing::context(tab, menu.at),
            Menu::Table => editing::table(),
            Menu::Insert => editing::insert(),
            Menu::Heading => editing::headings(tab),
            Menu::BodyWidth | Menu::Colors => Vec::new(), // custom panels
            Menu::Zoom => settings::zoom(self.prefs.zoom),
            Menu::Recent => file::recent(&self.prefs.recent),
            Menu::Tabs => file::tabs(self.session.tabs(), self.session.active_index()),
        }
    }
}
