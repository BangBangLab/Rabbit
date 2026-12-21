//! Keep small per-file reading positions separate from recovery drafts.
//! No text or line scans are needed, even for the end of a multi-GiB file.
use super::{Preferences, Rabbit, Tab, links::same_path, view::Split};
use rabbit_markdown::{
    convert,
    storage::{Encoding, Stamp},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

mod restart;
pub(super) use restart::Snapshot;

const MAX_RECENT: usize = 16;
const MAX_TABS: usize = 8;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
struct Place {
    stamp: Stamp,
    encoding: Encoding,
    #[serde(flatten)]
    view: Position,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
struct Position {
    top: usize,
    offset: f32,
    head: usize,
    source: bool,
    split: Option<f32>,
}

impl Position {
    fn capture(tab: &Tab) -> Self {
        Self {
            top: tab.view.anchor,
            offset: tab.view.offset,
            head: tab.edit.sel.head,
            source: tab.view.source,
            split: tab.split.as_deref().map(|s| s.ratio),
        }
    }
    fn restore(self, tab: &mut Tab, navigate: bool) {
        if self.top > tab.edit.buf.len() || self.head > tab.edit.buf.len() {
            return;
        }
        tab.view.source = self.source;
        if navigate {
            // Do not leave a previous selection armed for replacement.
            tab.edit.mov(tab.edit.buf.floor(self.head), false);
            tab.view.jump(tab.edit.buf.floor(self.top));
            tab.view.offset = self.offset.clamp(0., 32768.);
        }
        tab.split = self.split.map(|ratio| {
            let mut split = Split::new(&tab.view);
            split.ratio = ratio.clamp(0.22, 0.78);
            Box::new(split)
        });
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct History {
    pub record: bool,
    pub positions: bool,
    pub reopen: bool,
    places: Vec<(PathBuf, Place)>,
    session: Vec<PathBuf>,
    front: Option<PathBuf>,
}
impl Default for History {
    fn default() -> Self {
        Self {
            record: true,
            positions: true,
            reopen: false,
            places: vec![],
            session: vec![],
            front: None,
        }
    }
}

#[derive(Default)]
pub(super) struct Runtime {
    closed: Vec<PathBuf>,
    queue: VecDeque<PathBuf>,
    opening: Option<PathBuf>,
    skipped: usize,
    exiting: Vec<(u64, Option<PathBuf>)>,
    front_id: u64,
    restart: Option<Snapshot>,
}

fn local_text(path: &Path) -> bool {
    path.is_absolute() && convert::TEXT_INPUTS.contains(&convert::ext(path).as_str())
}

impl Preferences {
    pub(super) fn remember(&mut self, path: PathBuf) {
        if self.history.record {
            self.recent.retain(|p| !same_path(p, &path));
            self.recent.insert(0, path);
            self.recent.truncate(MAX_RECENT);
            self.sanitize_history();
        }
    }
    pub(super) fn sanitize_history(&mut self) {
        let h = &mut self.history;
        if !h.record {
            self.recent.clear();
        }
        // Clearing or evicting a recent document forgets all related paths.
        let known = |p: &Path| self.recent.iter().any(|r| same_path(r, p)) && local_text(p);
        h.places.retain(|(p, _)| h.positions && known(p));
        h.places.truncate(MAX_RECENT);
        h.session.retain(|p| h.reopen && known(p));
        h.session.truncate(MAX_TABS);
        if h.front.as_ref().is_some_and(|p| !h.session.contains(p)) {
            h.front = None;
        }
    }
    pub(super) fn has_session(&self) -> bool {
        self.history.record && self.history.reopen && !self.history.session.is_empty()
    }
    pub(super) fn capture(&mut self, tab: &Tab) {
        let (Some(path), Some(stamp)) = (&tab.file, tab.stamp) else {
            return;
        };
        if !self.history.record
            || !self.history.positions
            || tab.reading.is_some()
            || tab.edit.dirty()
            || !tab.edit.buf.writable()
            || !local_text(path)
            || !self.recent.iter().any(|r| same_path(r, path))
        {
            return;
        }
        let place = Place {
            stamp,
            encoding: tab.encoding,
            view: Position::capture(tab),
        };
        let places = &mut self.history.places;
        if let Some((_, old)) = places.iter_mut().find(|(p, _)| same_path(p, path)) {
            *old = place;
        } else {
            places.push((path.to_owned(), place));
        }
    }
    fn place(&self, path: &Path) -> Option<Place> {
        if !self.history.positions || !self.history.record {
            return None;
        }
        self.history
            .places
            .iter()
            .find(|(p, _)| same_path(p, path))
            .map(|(_, place)| *place)
    }
    /// Old encodings without a BOM may be indistinguishable from plain ASCII
    /// in the first 64 KiB. Check the stamp on the file worker before reuse.
    pub(super) fn encoding_hint(&self, path: &Path) -> Option<(Stamp, Encoding)> {
        self.place(path)
            .filter(|p| !matches!(p.encoding, Encoding::Utf8 | Encoding::Utf8Bom))
            .map(|p| (p.stamp, p.encoding))
    }
    pub(super) fn restore_place(&self, tab: &mut Tab, navigate: bool) {
        let Some(place) = tab.file.as_deref().and_then(|p| self.place(p)) else {
            return;
        };
        if tab.stamp != Some(place.stamp)
            || tab.encoding != place.encoding
            || tab.edit.dirty()
            || tab.reading.is_some()
        {
            return;
        }
        place.view.restore(tab, navigate);
    }
}

impl Rabbit {
    pub(super) fn forget_history(&mut self) {
        self.prefs.recent.clear();
        self.prefs.sanitize_history();
        self.resume = Runtime::default();
        self.persist();
    }
    pub(super) fn remember_close(&mut self, i: usize) {
        let tab = &self.session.tabs()[i];
        self.prefs.capture(tab);
        if self.quitting {
            // Save As during the quit prompts may have given a new document a name.
            if let Some((_, path)) = self.resume.exiting.iter_mut().find(|(id, _)| *id == tab.id) {
                *path = tab.file.clone();
            }
        } else if self.prefs.history.record
            && tab.reading.is_none()
            && let Some(path) = &tab.file
            && local_text(path)
            && self.prefs.recent.iter().any(|p| same_path(path, p))
        {
            let closed = &mut self.resume.closed;
            closed.retain(|p| !same_path(p, path));
            closed.push(path.clone());
            if closed.len() > MAX_RECENT {
                closed.remove(0);
            }
        }
        self.persist();
    }
    pub(super) fn reopen_closed(&mut self) {
        while let Some(path) = self.resume.closed.pop() {
            if self.prefs.recent.iter().any(|p| same_path(p, &path))
                && !self
                    .session
                    .tabs()
                    .iter()
                    .any(|tab| tab.file.as_ref().is_some_and(|p| same_path(p, &path)))
            {
                self.open_at(path, None);
                return;
            }
        }
        self.notice(tr!("没有可以重开的文稿"));
    }
    pub(super) fn prepare_exit(&mut self) {
        self.resume.front_id = self.tab().id;
        self.resume.exiting = self
            .session
            .tabs()
            .iter()
            .map(|t| (t.id, t.file.clone()))
            .collect();
    }
    pub(super) fn finish_session(&mut self) {
        if self.resume.exiting.is_empty() {
            self.prepare_exit();
        }
        for tab in self.session.tabs() {
            self.prefs.capture(tab);
        }
        let history = &mut self.prefs.history;
        history.session.clear();
        history.front = None;
        if history.record && history.reopen {
            let mut entries: Vec<_> = self
                .resume
                .exiting
                .iter()
                .filter_map(|(id, saved)| {
                    let path = self
                        .session
                        .tabs()
                        .iter()
                        .find(|t| t.id == *id)
                        .and_then(|tab| tab.file.as_ref())
                        .or(saved.as_ref())?;
                    (local_text(path) && self.prefs.recent.iter().any(|p| same_path(p, path)))
                        .then_some((*id, path))
                })
                .collect();
            if let Some(i) = entries
                .iter()
                .position(|(id, _)| *id == self.resume.front_id)
            {
                history.front = Some(entries[i].1.clone());
                if i >= MAX_TABS {
                    entries.drain(..i + 1 - MAX_TABS);
                }
            }
            history.session = entries
                .into_iter()
                .take(MAX_TABS)
                .map(|(_, p)| p.to_owned())
                .collect();
        }
    }
    pub(super) fn begin_session(&mut self) {
        self.prefs.sanitize_history();
        if !self.prefs.has_session() {
            return;
        }
        let h = &self.prefs.history;
        self.resume.queue = h
            .front
            .iter()
            .chain(h.session.iter().filter(|p| Some(*p) != h.front.as_ref()))
            .cloned()
            .collect();
        self.next_in_session();
    }
    /// Draft recovery finishes first. Restore the active file first and
    /// serialize the rest so a session of huge files won't stall startup.
    pub(super) fn next_in_session(&mut self) {
        if !self.jobs.is_idle() || self.quitting || self.exit {
            return;
        }
        self.resume.opening = None;
        if self.resume.restart.is_none() && !self.prefs.history.reopen {
            self.resume.queue.clear();
        }
        while let Some(path) = self.resume.queue.pop_front() {
            if (self.resume.restart.is_none() && !self.prefs.history.session.contains(&path))
                || self
                    .session
                    .tabs()
                    .iter()
                    .any(|t| t.file.as_ref().is_some_and(|p| same_path(p, &path)))
            {
                continue;
            }
            self.resume.opening = Some(path.clone());
            self.open_at(path, None);
            if !self.jobs.is_idle() {
                return;
            }
            self.resume.opening = None;
        }
        if let Some(snapshot) = self.resume.restart.take() {
            self.finish_restart(snapshot);
        }
        if self.resume.skipped != 0 {
            let count = std::mem::take(&mut self.resume.skipped);
            self.notice(msg!("有 {0} 份文稿未能重新打开。", count));
        }
    }
    pub(super) fn skipped_in_session(&mut self, path: &Path) -> bool {
        if self.resume.opening.as_deref() == Some(path) {
            self.resume.skipped += 1;
            return true;
        }
        false
    }
    pub(super) fn admit_document(&mut self, tab: Tab, explicit: bool) -> u64 {
        if explicit
            || self.resume.opening.is_none()
            || tab.file != self.resume.opening
            || (self.session.tabs().len() == 1 && self.tab().is_blank() && !self.tab().saving)
        {
            self.add_tab(tab);
            return self.tab().id;
        }
        // Opening another document, typing in the blank window or recovering
        // a draft takes priority. Later files never steal the input focus.
        let order = &self.prefs.history.session;
        let rank = |t: &Tab| {
            order
                .iter()
                .position(|p| t.file.as_ref() == Some(p))
                .unwrap_or(usize::MAX)
        };
        let position = rank(&tab);
        let i = self
            .session
            .tabs()
            .iter()
            .position(|t| rank(t) > position)
            .unwrap_or(self.session.tabs().len());
        let id = self.session.insert_background(i, tab);
        self.ctx.request_repaint();
        id
    }
}
