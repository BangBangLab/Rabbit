//! Prepare an ordered batch on an immutable snapshot. One revision check
//! commits the entire operation, so concurrent typing can never be lost.
use super::{Editor, Selection, Structure, syntax};
use crate::buffer::{Buffer, Builder};
use std::{io, ops::Range};

pub struct PendingEdits {
    before: Buffer,
    revision: u64,
    builder: Builder,
    first: usize,
    count: usize,
    delta: isize,
    positions: Vec<(usize, usize)>,
    next: usize,
}

pub struct PreparedEdits {
    before: Buffer,
    revision: u64,
    result: Buffer,
    syntax: Structure,
    count: usize,
    first: usize,
    positions: Vec<(usize, usize)>,
}

impl PendingEdits {
    pub fn original(&self) -> &Buffer {
        &self.before
    }
    /// Ranges use byte offsets in the *original* document. Ranges that
    /// overlap, go backwards or cut a UTF-8 sequence are rejected.
    pub fn push(&mut self, range: &Range<usize>, value: &str) -> io::Result<()> {
        if self.before.floor(range.start) != range.start
            || self.before.floor(range.end) != range.end
        {
            return Err(io::Error::other("替换位置位于字符或换行符中间。"));
        }
        self.push_match(range, value)
    }
    pub(crate) fn push_match(&mut self, range: &Range<usize>, value: &str) -> io::Result<()> {
        self.builder.push(range, value)?;
        if self.count == 0 {
            self.first = range.start + value.len();
        }
        self.count += 1;
        while let Some((old, new)) = self.positions.get_mut(self.next) {
            if *old >= range.end {
                break;
            }
            *new = (*old).min(range.start).saturating_add_signed(self.delta);
            self.next += 1;
        }
        self.delta += value.len() as isize - range.len() as isize;
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<PreparedEdits> {
        for (old, new) in &mut self.positions[self.next..] {
            *new = old.saturating_add_signed(self.delta);
        }
        let result = self.builder.finish()?;
        Ok(PreparedEdits {
            before: self.before,
            revision: self.revision,
            syntax: Structure::initial(&result),
            first: result.floor(self.first),
            result,
            count: self.count,
            positions: self.positions,
        })
    }
}

impl PreparedEdits {
    pub fn count(&self) -> usize {
        self.count
    }
}

impl Editor {
    pub fn pending_edits(&mut self) -> PendingEdits {
        let mut positions = vec![];
        self.navigation.positions(|p| positions.push((*p, 0)));
        positions.sort_unstable();
        positions.dedup();
        PendingEdits {
            before: self.buf.clone(),
            revision: self.revision,
            builder: Builder::new(&self.buf),
            first: 0,
            count: 0,
            delta: 0,
            next: 0,
            positions,
        }
    }
    /// A stale or empty transaction does not affect selection or undo history.
    pub fn apply_edits(&mut self, done: PreparedEdits) -> bool {
        if done.revision != self.revision
            || !self.buf.same(&done.before)
            || !self.buf.writable()
            || !done.result.writable()
            || done.count == 0
        {
            return false;
        }
        self.checkpoint();
        self.buf = done.result;
        self.sel = Selection::at(done.first);
        self.visual = None;
        self.navigation.positions(|p| {
            if let Ok(i) = done.positions.binary_search_by_key(p, |(old, _)| *old) {
                *p = done.positions[i].1;
            }
            *p = self.buf.floor(*p);
        });
        self.navigation.unfold_all();
        self.pairs.clear();
        self.fields.clear();
        self.scanning = None;
        self.syntax = done.syntax;
        self.indexed_full = self.buf.len() <= syntax::FOREGROUND;
        self.revision += 1;
        true
    }
}
