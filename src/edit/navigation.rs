//! Section folding and a per-document list of jump destinations. Neither
//! operation changes the buffer or adds an undo step.
use super::{Editor, Selection};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub start: usize,
    pub body: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Destination {
    pub sel: Selection,
    pub top: usize,
    pub offset: f32,
}

#[derive(Default)]
pub struct Navigation {
    folded: Vec<Section>,
    back: Vec<Visit>,
    forward: Vec<Visit>,
}

#[derive(Clone, Copy, PartialEq)]
enum Visit {
    Position(Destination),
    Document(u64),
}

impl Navigation {
    pub(super) fn positions(&mut self, mut visit: impl FnMut(&mut usize)) {
        for item in self.back.iter_mut().chain(&mut self.forward) {
            let Visit::Position(d) = item else {
                continue;
            };
            visit(&mut d.top);
            visit(&mut d.sel.anchor);
            visit(&mut d.sel.head);
        }
    }
    pub fn remember(&mut self, from: Destination) {
        self.push(false, Visit::Position(from));
        self.forward.clear();
    }
    fn push(&mut self, forward: bool, visit: Visit) {
        let history = if forward {
            &mut self.forward
        } else {
            &mut self.back
        };
        if history.last() != Some(&visit) {
            if history.len() >= 128 {
                history.remove(0);
            }
            history.push(visit);
        }
    }
    /// A document keeps its own live selection and viewport. Tab identifiers
    /// remain stable when other tabs move or close and never reopen old files.
    pub fn remember_document(&mut self, id: u64) {
        self.push(false, Visit::Document(id));
        self.forward.clear();
    }
    pub fn return_document(&mut self, id: u64, forward: bool) {
        self.push(forward, Visit::Document(id));
    }
    pub fn take_document(&mut self, forward: bool) -> Option<u64> {
        let history = if forward {
            &mut self.forward
        } else {
            &mut self.back
        };
        let Visit::Document(id) = *history.last()? else {
            return None;
        };
        history.pop();
        Some(id)
    }

    pub fn travel(&mut self, now: Destination, forward: bool) -> Option<Destination> {
        let (take, save) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        let Visit::Position(next) = *take.last()? else {
            return None;
        };
        take.pop();
        save.push(Visit::Position(now));
        Some(next)
    }

    pub fn folded(&self, p: usize) -> Option<Section> {
        let i = self
            .folded
            .partition_point(|s| s.start <= p)
            .checked_sub(1)?;
        let section = self.folded[i];
        (p < section.end).then_some(section)
    }

    pub fn unfold_all(&mut self) {
        self.folded.clear();
    }
    pub fn fold_count(&self) -> usize {
        self.folded.len()
    }

    pub(super) fn reveal(&mut self, sel: Selection, len: usize) {
        let r = sel.range();
        let from = self
            .folded
            .partition_point(|s| s.end <= r.start && s.end != len);
        let to = self.folded.partition_point(|s| s.body <= r.end);
        if from < to {
            self.folded.drain(from..to);
        }
    }

    pub(super) fn edit(&mut self, r: &Range<usize>, n: usize) {
        let delta = n as isize - r.len() as isize;
        let shift = |p: &mut usize| {
            if *p >= r.end {
                *p = p.saturating_add_signed(delta);
            } else if *p > r.start {
                *p = r.start;
            }
        };
        self.positions(shift);
        // Only folds entirely outside this change can be reused. Editing
        // a heading must never accidentally hide newly typed paragraphs.
        let from = self.folded.partition_point(|s| s.end < r.start);
        let to = self.folded.partition_point(|s| s.start <= r.end);
        if from < to {
            self.folded.drain(from..to);
        }
        for s in &mut self.folded[from..] {
            shift(&mut s.start);
            shift(&mut s.body);
            shift(&mut s.end);
        }
    }
}

impl Editor {
    /// A partial outline cannot prove where its last section ends. Wait
    /// for a real boundary before offering to fold or export that section.
    pub fn section(&self, pos: usize) -> Option<Section> {
        let headings = &self.syntax.headings;
        let i = headings.partition_point(|h| h.at <= pos).checked_sub(1)?;
        let h = &headings[i];
        let end = headings[i + 1..]
            .iter()
            .find(|next| next.level <= h.level)
            .map(|h| h.at)
            .or_else(|| (self.indexed_full && !self.syntax.truncated).then(|| self.buf.len()))?;
        (h.body <= end).then_some(Section {
            start: h.at,
            body: h.body,
            end,
        })
    }

    fn keep_selection_visible(&mut self) {
        let r = self.sel.range();
        let i = self
            .navigation
            .folded
            .partition_point(|s| s.end <= r.start && s.end != self.buf.len());
        if let Some(s) = self.navigation.folded.get(i)
            && s.body <= r.end
        {
            self.sel = Selection::at(self.buf.line_from(s.start).end);
            self.last = None;
        }
    }

    pub fn toggle_section(&mut self, pos: usize) -> bool {
        if let Some(s) = self.navigation.folded(pos) {
            self.navigation
                .folded
                .retain(|other| other.start != s.start);
            return true;
        }
        let Some(section) = self.section(pos).filter(|s| s.body < s.end) else {
            return false;
        };
        let folds = &mut self.navigation.folded;
        let from = folds.partition_point(|s| s.start < section.start);
        let to = folds.partition_point(|s| s.start < section.end);
        folds.splice(from..to, [section]);
        self.keep_selection_visible();
        true
    }

    pub fn fold_sections(&mut self) -> usize {
        let mut folds = Vec::new();
        let mut next = 0;
        for heading in &self.syntax.headings {
            if heading.at < next {
                continue;
            }
            if let Some(section) = self.section(heading.at).filter(|s| s.body < s.end) {
                next = section.end;
                folds.push(section);
            }
        }
        self.navigation.folded = folds;
        self.keep_selection_visible();
        self.navigation.folded.len()
    }
}
