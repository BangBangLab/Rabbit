//! Saved base, preview completion and undoable document snapshots.
use super::{Buffer, Editor, Selection, visual};
use std::collections::VecDeque;

#[derive(Clone)]
struct Snapshot {
    buf: Buffer,
    sel: Selection,
    visual: Option<visual::Visual>,
}

pub(super) struct History {
    saved: Option<Buffer>,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    pub(super) fn new(saved: Option<Buffer>) -> Self {
        Self {
            saved,
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }

    fn is_saved(&self, buffer: &Buffer) -> bool {
        self.saved.as_ref().is_some_and(|saved| saved.same(buffer))
    }
}

impl Editor {
    pub fn dirty(&self) -> bool {
        !self.history.is_saved(&self.buf)
    }
    pub fn mark_saved(&mut self, saved: Buffer) {
        self.history.saved = Some(saved);
        self.last = None;
    }
    /// Adopt an explicitly reviewed disk version as the new save base, keeping
    /// the previous local text reachable with one Undo. No file is written.
    pub fn accept_merge(
        &mut self,
        prepared: crate::merge::Prepared,
        newline: &'static str,
    ) -> bool {
        if !self.buf.same(&prepared.original)
            || !self.buf.writable()
            || !prepared.result.writable()
            || !prepared.saved.writable()
            || !self.history.is_saved(&prepared.base)
        {
            return false;
        }
        if !self.buf.same(&prepared.result) {
            self.checkpoint();
            self.restore(Snapshot {
                buf: prepared.result,
                sel: Selection::at(prepared.head),
                visual: None,
            });
        }
        self.newline = newline;
        self.mark_saved(prepared.saved);
        true
    }
    pub fn saved_snapshot(&self) -> Option<Buffer> {
        self.history.saved.clone()
    }
    /// Finish opening a large document while preserving edits made in its
    /// preview. Neither undo nor redo may ever resurrect a truncated file.
    pub fn complete_loading(&mut self, full: Buffer, newline: &'static str) -> std::io::Result<()> {
        let invalid = || {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "文稿开头与读取结果不一致，已停止合并。",
            )
        };
        let prefix = self.history.saved.as_ref().ok_or_else(invalid)?;
        let n = prefix.len();
        if n > full.len()
            || full.floor(n) != n
            || full.try_bytes(0..n)? != prefix.try_bytes(0..n)?
        {
            return Err(invalid());
        }
        let tail = full.slice(n..full.len());
        let extend = |buf: &mut Buffer, sel: &mut Selection| {
            *buf = if buf.same(prefix) {
                full.clone()
            } else {
                buf.with_tail(&tail)
            };
            sel.head = buf.floor(sel.head);
            sel.anchor = buf.floor(sel.anchor);
        };
        for state in self
            .history
            .undo
            .iter_mut()
            .chain(self.history.redo.iter_mut())
        {
            extend(&mut state.buf, &mut state.sel);
        }
        extend(&mut self.buf, &mut self.sel);
        self.history.saved = Some(full);
        self.newline = newline;
        self.reindex();
        self.revision += 1;
        self.last = None;
        Ok(())
    }
    pub fn detach(&mut self) {
        self.history.saved = None;
        self.last = None;
        self.revision += 1;
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            buf: self.buf.clone(),
            sel: self.sel,
            visual: self.visual,
        }
    }
    fn restore(&mut self, state: Snapshot) {
        self.buf = state.buf;
        self.sel = state.sel;
        self.visual = state.visual;
        self.reindex();
        self.revision += 1;
        self.last = None;
    }
    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }
    pub fn undo(&mut self) {
        if let Some(previous) = self.history.undo.pop_back() {
            self.history.redo.push(self.snapshot());
            self.restore(previous);
        }
    }
    pub fn redo(&mut self) {
        if let Some(next) = self.history.redo.pop() {
            self.history.undo.push_back(self.snapshot());
            self.restore(next);
        }
    }
    pub(super) fn checkpoint(&mut self) {
        self.history.undo.push_back(self.snapshot());
        if self.history.undo.len() > 512 {
            self.history.undo.pop_front();
        }
        self.history.redo.clear();
        self.last = None;
    }
}
