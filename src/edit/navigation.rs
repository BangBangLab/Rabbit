//! Section and code folding and a per-document list of jump destinations. Neither
//! operation changes the buffer or adds an undo step.
use super::{Buffer, Editor, Section, Selection};
use crate::syntax::{Block, BlockKind};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Destination {
    pub sel: Selection,
    pub top: usize,
    pub offset: f32,
}

#[derive(Default)]
pub struct Navigation {
    folded: Vec<Section>,
    code: Vec<Section>,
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
        self.code.clear();
    }
    pub fn fold_count(&self) -> usize {
        self.folded.len() + self.code.len()
    }

    /// Only honor the fold while the parser still recognizes the same fence.
    pub fn code_folded(&self, block: &Block) -> bool {
        block.closed
            && matches!(block.kind, BlockKind::Code(_))
            && self
                .code
                .binary_search_by_key(&block.start, |s| s.start)
                .is_ok_and(|i| self.code[i].end == block.next)
    }

    pub(super) fn reveal(&mut self, sel: Selection, buf: &Buffer) {
        let r = sel.range();
        // A newline after a closing fence leaves an editable empty line.
        let eof = r.start == buf.len();
        let fence_end =
            eof && !self.code.is_empty() && buf.byte(r.start.saturating_sub(1)) != Some(b'\n');
        for (folds, include_end) in [(&mut self.folded, eof), (&mut self.code, fence_end)] {
            let from =
                folds.partition_point(|s| s.end < r.start || !include_end && s.end == r.start);
            let to = folds.partition_point(|s| s.body <= r.end);
            if from < to {
                folds.drain(from..to);
            }
        }
    }

    pub(super) fn edit(&mut self, before: &Buffer, r: &Range<usize>, n: usize) {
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
        let next_line =
            r.start < before.len() || before.byte(r.start.saturating_sub(1)) == Some(b'\n');
        for (folds, after) in [(&mut self.folded, false), (&mut self.code, next_line)] {
            let from = folds.partition_point(|s| s.end < r.start || after && s.end == r.start);
            let to = folds.partition_point(|s| s.start <= r.end);
            if from < to {
                folds.drain(from..to);
            }
            for s in &mut folds[from..] {
                shift(&mut s.start);
                shift(&mut s.body);
                shift(&mut s.end);
            }
        }
    }
}

impl Editor {
    pub fn section(&self, pos: usize) -> Option<Section> {
        self.syntax
            .section(pos, self.indexed_full.then(|| self.buf.len()))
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

    /// Code folds are independent of heading folds. A chapter can be
    /// collapsed and reopened without losing the reader's code preferences.
    pub fn toggle_code_fold(&mut self, start: usize) -> bool {
        let Some(block) = self
            .syntax
            .block(start)
            .filter(|b| b.start == start && b.closed && matches!(b.kind, BlockKind::Code(_)))
        else {
            return false;
        };
        let collapsed = self.navigation.code_folded(block);
        let folds = &mut self.navigation.code;
        let from = folds.partition_point(|s| s.end <= start);
        let to = folds.partition_point(|s| s.start < block.next);
        folds.drain(from..to);
        if !collapsed {
            // Selecting a hidden fence, including its first line, reveals it.
            folds.insert(
                from,
                Section {
                    start,
                    body: start,
                    end: block.next,
                },
            );
            let r = self.sel.range();
            let at_end = r.start == self.buf.len()
                && self.buf.byte(r.start.saturating_sub(1)) != Some(b'\n');
            if r.end >= start && (r.start < block.next || at_end && block.next == r.start) {
                self.sel = Selection::at(start);
                self.visual = None;
                self.last = None;
            }
        }
        true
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
