//! Tab identity, ordering and selection live together. Background results
//! address a tab by its serial even when another tab has taken its place.
use super::{Preferences, Tab};

pub(super) struct Session {
    tabs: Vec<Tab>,
    active: usize,
    serial: u64,
    pub(super) untitled: usize,
}

impl Session {
    pub(super) fn new(mut first: Tab) -> Self {
        first.id = 1;
        Self {
            tabs: vec![first],
            active: 0,
            serial: 1,
            untitled: 1,
        }
    }

    pub(super) fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub(super) fn tabs_mut(&mut self) -> &mut [Tab] {
        &mut self.tabs
    }

    pub(super) fn active_index(&self) -> usize {
        self.active
    }

    pub(super) fn current(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub(super) fn current_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    pub(super) fn blank(&mut self) -> Tab {
        loop {
            let tab = Tab::blank(self.untitled);
            self.untitled += 1;
            if !self.tabs.iter().any(|open| open.title == tab.title) {
                return tab;
            }
        }
    }

    pub(super) fn assign_id(&mut self, tab: &mut Tab) {
        self.serial += 1;
        tab.id = self.serial;
    }

    pub(super) fn push(&mut self, mut tab: Tab) -> usize {
        self.assign_id(&mut tab);
        let first = self.current();
        if self.tabs.len() == 1
            && !tab.is_blank()
            && (first.is_blank() || first.demo && !first.edit.dirty() && tab.demo)
            && !first.saving
        {
            self.tabs.clear();
        }
        self.tabs.push(tab);
        self.tabs.len() - 1
    }

    pub(super) fn insert_background(&mut self, at: usize, mut tab: Tab) -> u64 {
        self.assign_id(&mut tab);
        self.tabs.insert(at, tab);
        if at <= self.active {
            self.active += 1;
        }
        self.serial
    }

    pub(super) fn discard(&mut self, index: usize) -> usize {
        self.tabs.remove(index).forget_draft();
        self.ensure_document();
        // Removing a tab to the left only shifts the current tab's index.
        // Do not release a different tab's view or dismiss the active preview.
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len() - 1);
        self.active
    }

    /// Return whether switching tabs released the previous view.
    pub(super) fn activate(&mut self, index: usize, prefs: &mut Preferences) -> bool {
        let mut released = false;
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.outline_drag = None;
            prefs.capture(tab);
            if self.active != index {
                released = true;
                tab.view.release_rows();
                if let Some(split) = &mut tab.split {
                    split.release_rows();
                }
            }
        }
        self.active = index;
        self.current_mut().view.invalidate();
        released
    }

    fn ensure_document(&mut self) {
        if self.tabs.is_empty() {
            let mut blank = Tab::blank(1);
            self.assign_id(&mut blank);
            self.tabs.push(blank);
        }
    }

    pub(super) fn take_for_restart(&mut self) -> Vec<Tab> {
        std::mem::take(&mut self.tabs)
    }

    pub(super) fn restore(&mut self, tabs: Vec<Tab>, active: usize) {
        self.tabs = tabs;
        self.ensure_document();
        self.active = active.min(self.tabs.len() - 1);
        self.current_mut().view.invalidate();
    }
}
